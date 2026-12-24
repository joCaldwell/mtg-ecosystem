use super::*;

impl RulesTxn {
    #[inline]
    pub(crate) fn update_library_position_memory(
        &mut self,
        event: &ProposedEvent,
        actual: &EventFacts,
    ) {
        update_library_position_memory(self, event, actual)
    }

    /// Only an explicit reveal establishes public knowledge of a found
    /// card's position. The CR 701.24b shuffle excludes it.
    #[inline]
    pub(super) fn remember_revealed_library_top(&mut self, object: ObjectId) {
        remember_revealed_library_top(self, object)
    }

    /// CR 401.4: cards that enter one library together from other zones
    /// take an order no other seat sees, so none of their positions stay
    /// known.
    #[inline]
    pub(super) fn forget_batched_library_entrants(&mut self, occurrences: &[OccurrenceResult]) {
        forget_batched_library_entrants(self, occurrences)
    }

    #[inline]
    pub(crate) fn known_library_positions(
        &self,
        viewer: PlayerId,
    ) -> Result<Vec<KnownLibraryPosition>, String> {
        known_library_positions(self, viewer)
    }

    #[inline]
    pub(super) fn validate_library_position_memory(&self) -> Result<(), String> {
        validate_library_position_memory(self)
    }

    /// CR 401.4: before `placed` cards of `owner`'s library go to one end,
    /// forget each known position a seat can no longer derive. Every seat
    /// knows how many cards were placed, but not always which. A lone
    /// placed card is at that end. An unplaced card with every placed card
    /// on one side of it moves by none or all of them. With placed cards on
    /// both sides, its new position depends on the split, so it is
    /// forgotten.
    #[inline]
    pub(super) fn forget_straddled_library_positions(
        &mut self,
        owner: PlayerId,
        placed: &BTreeSet<CardId>,
    ) {
        forget_straddled_library_positions(self, owner, placed)
    }
}

fn update_library_position_memory(txn: &mut RulesTxn, event: &ProposedEvent, actual: &EventFacts) {
    if txn
        .state
        .knowledge
        .visibility
        .iter()
        .all(|k| k.public_tucked_cards.is_empty() && k.looked_library.is_empty())
    {
        return;
    }
    // A found card can leave from an unknown position. Publishing an
    // observed shift would disclose where the hidden selection was.
    let disturbed_library = actual
        .movement
        .as_ref()
        .and_then(|movement| match movement.from {
            Zone::Library { owner } => Some(owner),
            _ => None,
        });
    let objects = &txn.state.rules.objects;
    // A card one seat looked at keeps its place by the same rules as a
    // revealed one (CR 701.20d).
    let retained = |id: &ObjectId| {
        let Some(Object {
            id: current,
            zone: Zone::Library { owner },
            ..
        }) = objects.get(&id.card)
        else {
            return false;
        };
        if current != id || disturbed_library == Some(*owner) {
            return false;
        }
        match event {
            ProposedEvent::ShuffleLibrary { player }
            | ProposedEvent::ShuffleLibraryToTop { player, .. } => player != owner,

            // CR 401.4: the placement already forgot every position it
            // made unknowable, reading the library before it changed
            // (`forget_straddled_library_positions`).
            ProposedEvent::PlaceInLibrary { .. } => true,

            // Scry can hide the size of the portion sent to the
            // bottom. Opponents cannot update positions from that count.
            // Surveil reorders the kept cards secretly; positions of
            // that library are forgotten conservatively in both.
            ProposedEvent::PartitionLibraryTop { player, .. } => player != owner,

            // The chooser sees the reordered prefix. Other viewers
            // can still track the untouched tail through these actions,
            // whose order-preserving shift follows from public sizes.
            ProposedEvent::Setup { .. } => false,
            _ => true,
        }
    };
    for knowledge in &mut txn.state.knowledge.visibility {
        let drop_public = knowledge.public_tucked_cards.iter().any(|id| !retained(id));
        let drop_looked = knowledge.looked_library.iter().any(|id| !retained(id));
        if drop_public {
            knowledge.public_tucked_cards.retain(retained);
        }
        if drop_looked {
            knowledge.looked_library.retain(retained);
        }
    }
}
fn forget_straddled_library_positions(
    txn: &mut RulesTxn,
    owner: PlayerId,
    placed: &BTreeSet<CardId>,
) {
    if txn
        .state
        .knowledge
        .visibility
        .iter()
        .all(|k| k.public_tucked_cards.is_empty() && k.looked_library.is_empty())
    {
        return;
    }
    let Some(library) = txn.state.rules.libraries.get(&owner) else {
        return;
    };
    let mut above = 0;
    let mut forgotten = BTreeSet::new();
    for card in library {
        if placed.contains(card) {
            above += 1;
            if placed.len() > 1 {
                forgotten.insert(*card);
            }
        } else if above > 0 && above < placed.len() {
            forgotten.insert(*card);
        }
    }
    if forgotten.is_empty() {
        return;
    }
    let retained = |id: &ObjectId| !forgotten.contains(&id.card);
    for knowledge in &mut txn.state.knowledge.visibility {
        let drop_public = knowledge.public_tucked_cards.iter().any(|id| !retained(id));
        let drop_looked = knowledge.looked_library.iter().any(|id| !retained(id));
        if drop_public {
            knowledge.public_tucked_cards.retain(retained);
        }
        if drop_looked {
            knowledge.looked_library.retain(retained);
        }
    }
}
fn remember_revealed_library_top(txn: &mut RulesTxn, object: ObjectId) {
    for knowledge in &mut txn.state.knowledge.visibility {
        if !knowledge.public_tucked_cards.contains(&object) {
            knowledge.public_tucked_cards.insert(object);
        }
    }
}
fn forget_batched_library_entrants(txn: &mut RulesTxn, occurrences: &[OccurrenceResult]) {
    if txn
        .state
        .knowledge
        .visibility
        .iter()
        .all(|k| k.public_tucked_cards.is_empty() && k.looked_library.is_empty())
    {
        return;
    }
    let mut entrants: BTreeMap<PlayerId, BTreeSet<ObjectId>> = BTreeMap::new();
    let moves = occurrences
        .iter()
        .flat_map(|o| o.actual.movement.iter().chain(&o.actual.movements));
    for m in moves {
        for part in m.arrivals() {
            if let (Zone::Library { owner }, false) =
                (part.destination, matches!(m.from, Zone::Library { .. }))
            {
                entrants.entry(owner).or_default().insert(part.successor);
            }
        }
    }
    let forgotten: BTreeSet<_> = entrants
        .into_values()
        .filter(|e| e.len() > 1)
        .flatten()
        .collect();
    if forgotten.is_empty() {
        return;
    }
    for knowledge in &mut txn.state.knowledge.visibility {
        let drop_public = knowledge
            .public_tucked_cards
            .iter()
            .any(|id| forgotten.contains(id));
        let drop_looked = knowledge
            .looked_library
            .iter()
            .any(|id| forgotten.contains(id));
        if drop_public {
            knowledge
                .public_tucked_cards
                .retain(|id| !forgotten.contains(id));
        }
        if drop_looked {
            knowledge
                .looked_library
                .retain(|id| !forgotten.contains(id));
        }
    }
}
fn known_library_positions(
    txn: &RulesTxn,
    viewer: PlayerId,
) -> Result<Vec<KnownLibraryPosition>, String> {
    let seat = &txn.state.knowledge.visibility[viewer.0 as usize];
    // CR 701.20e: what this seat alone looked at joins what every seat saw.
    // CR 401.5: private and public tops are live, never remembered here.
    let tops = txn.visible_tops(viewer)?;
    if seat.public_tucked_cards.is_empty() && seat.looked_library.is_empty() && tops.is_empty() {
        return Ok(vec![]);
    }
    let knowledge: BTreeSet<_> = seat
        .public_tucked_cards
        .union(&seat.looked_library)
        .chain(&tops)
        .collect();
    let mut rows = Vec::with_capacity(knowledge.len());
    for id in knowledge {
        let Zone::Library { owner } = txn.current(*id)?.zone else {
            return Err("position memory must bind a library incarnation".into());
        };
        // Exact identity is private. Visible positions derive only for
        // retained memories, after invalidating secret order changes.
        let index = txn
            .state
            .rules
            .libraries
            .get(&owner)
            .and_then(|cards| cards.iter().position(|card| *card == id.card))
            .ok_or("remembered card absent from its library")?;
        rows.push(KnownLibraryPosition {
            library_owner: owner,
            position: u32::try_from(index + 1).map_err(|_| "library position resource limit")?,
            oracle_id: txn
                .state
                .rules
                .cards
                .get(&id.card)
                .ok_or("missing remembered card identity")?
                .oracle_id
                .clone(),
        });
    }
    rows.sort_by_key(|r| (r.library_owner, r.position));
    Ok(rows)
}
fn validate_library_position_memory(txn: &RulesTxn) -> Result<(), String> {
    let views = &txn.state.knowledge.visibility;
    // CR 708.9: every seat saw the same departure reveals, each of a
    // departed owner's own card (any card can be face down, CR 701.40a),
    // under distinct handles.
    if views.iter().any(|view| !view.revealed_face_down.is_empty()) {
        fn identities(view: &Knowledge) -> Vec<(PlayerId, &str)> {
            let mut rows: Vec<_> = view
                .revealed_face_down
                .iter()
                .map(|r| (r.owner, r.oracle_id.as_str()))
                .collect();
            rows.sort_unstable();
            rows
        }
        let handles_distinct = |view: &Knowledge| {
            let handles: Vec<_> = view
                .revealed_face_down
                .iter()
                .filter_map(|r| r.handle.as_ref())
                .collect();
            handles
                .iter()
                .enumerate()
                .all(|(i, h)| !handles[..i].contains(h))
        };
        let base_identities = identities(&views[0]);
        if views
            .iter()
            .any(|view| identities(view) != base_identities || !handles_distinct(view))
        {
            return Err("face-down departure reveals invariant".into());
        }
        let mut owned = BTreeMap::<(PlayerId, &str), usize>::new();
        for card in txn.state.rules.cards.values() {
            *owned.entry((card.owner, &card.oracle_id)).or_default() += 1;
        }
        let mut revealed = BTreeMap::<(PlayerId, &str), usize>::new();
        for r in views
            .first()
            .map_or(&[][..], |view| &view.revealed_face_down)
        {
            *revealed.entry((r.owner, &r.oracle_id)).or_default() += 1;
        }
        if revealed.iter().any(|(&(owner, oracle_id), count)| {
            txn.is_live(owner)
                || owner.0 as usize >= txn.state.rules.players.len()
                || owned
                    .get(&(owner, oracle_id))
                    .is_none_or(|owned| owned < count)
        }) {
            return Err("face-down departure reveals invariant".into());
        }
    }
    if views
        .iter()
        .any(|view| view.public_tucked_cards != views[0].public_tucked_cards)
    {
        return Err("public library positions differ between seats".into());
    }
    // CR 400.7: a remembered position names an incarnation still in a
    // library. A card that left is a new object, and its memory is stale.
    if views.iter().any(|view| {
        view.public_tucked_cards
            .iter()
            .chain(&view.looked_library)
            .any(|id| {
                !matches!(txn.state.rules.objects.get(&id.card),
                Some(Object { id: current, zone: Zone::Library { .. }, .. }) if current == id)
            })
    }) {
        return Err("stale library position memory".into());
    }
    for seat in 0..4 {
        txn.publicly_searched_hand(PlayerId(seat))?;
        txn.known_library_positions(PlayerId(seat))?;
        validate_looked(txn, PlayerId(seat))?;
    }
    Ok(())
}
/// CR 701.20e, 402.3: a seat's private memory names only live other owners'
/// hands, never more copies than the owner holds, and current library cards.
fn validate_looked(txn: &RulesTxn, viewer: PlayerId) -> Result<(), String> {
    let seat = &txn.state.knowledge.visibility[viewer.0 as usize];
    for (owner, rows) in &seat.looked_hand {
        if *owner == viewer || !txn.is_live(*owner) || rows.is_empty() {
            return Err("looked hand memory of an invalid owner".into());
        }
        for (oracle, known) in rows {
            if *known == 0 || *known > held_in_hand(txn, *owner, oracle) {
                return Err("looked hand memory exceeds the cards held".into());
            }
        }
    }
    for id in &seat.looked_library {
        match txn.state.rules.objects.get(&id.card) {
            Some(Object {
                id: current,
                zone: Zone::Library { .. },
                ..
            }) if current == id => {}
            _ => return Err("looked library memory must bind a library card".into()),
        }
    }
    Ok(())
}
fn held_in_hand(txn: &RulesTxn, owner: PlayerId, oracle: &str) -> u32 {
    let held = txn
        .state
        .rules
        .objects
        .values()
        .filter(|o| o.zone == Zone::Hand { owner })
        .filter(|o| {
            txn.state
                .rules
                .cards
                .get(&o.id.card)
                .is_some_and(|card| card.oracle_id == oracle)
        })
        .count();
    u32::try_from(held).unwrap_or(u32::MAX)
}

impl RulesTxn {
    /// Hand cards of every owner with publicly known hand identities,
    /// captured before an event so its departures can be classified.
    #[inline]
    pub(super) fn known_hand_cards(&self) -> Vec<ObjectId> {
        known_hand_cards(self)
    }

    /// CR 400.2, 400.7, 701.23e: revealed hand knowledge is a minimum count
    /// per owner and Oracle identity, never a private incarnation. A card
    /// that leaves the hand into a public zone names its identity, so one
    /// known copy of it is consumed whichever copy it was. A departure into
    /// a hidden zone could have been any card, so one copy of every known
    /// identity is consumed. A departed owner's hand left the game.
    #[inline]
    pub(super) fn forget_departed_hand_cards(
        &mut self,
        before: Vec<ObjectId>,
    ) -> Result<(), String> {
        forget_departed_hand_cards(self, before)
    }

    /// The publicly known copies of `card`'s identity in its owner's hand.
    /// Every seat holds the same counts.
    #[inline]
    pub(super) fn known_hand_count(&self, card: CardId) -> u32 {
        known_hand_count(self, card)
    }

    /// CR 601.2i: a reversed announcement puts the card back where it was
    /// announced from, restoring the known copy its departure consumed.
    #[inline]
    pub(super) fn restore_known_hand_copy(&mut self, card: CardId) {
        restore_known_hand_copy(self, card)
    }

    /// CR 701.23e: every player saw `cards` enter `owner`'s hand revealed.
    #[inline]
    pub(super) fn remember_revealed_hand(
        &mut self,
        owner: PlayerId,
        cards: &[ObjectId],
    ) -> Result<(), String> {
        remember_revealed_hand(self, owner, cards)
    }

    /// CR 701.20a: every player saw `cards`, distinct cards already in
    /// `owner`'s hand, revealed there. A revealed card may be one already
    /// known, so each identity's known count rises only to the number of
    /// its copies revealed now.
    #[inline]
    pub(in crate::engine) fn remember_revealed_hand_cards(
        &mut self,
        owner: PlayerId,
        cards: &[ObjectId],
    ) -> Result<(), String> {
        remember_revealed_hand_cards(self, owner, cards)
    }

    /// CR 701.20e, 402.3: `viewer` alone looked at `cards`, distinct cards
    /// in another `owner`'s hand. Each identity's count rises only to the
    /// number of its copies seen now.
    #[inline]
    pub(in crate::engine) fn remember_looked_hand_cards(
        &mut self,
        viewer: PlayerId,
        owner: PlayerId,
        cards: &[ObjectId],
    ) -> Result<(), String> {
        remember_looked_hand_cards(self, viewer, owner, cards)
    }

    /// CR 701.20e, 701.23a: `viewer` alone saw these library cards and knows
    /// where they are.
    #[inline]
    pub(in crate::engine) fn remember_looked_library_cards(
        &mut self,
        viewer: PlayerId,
        cards: &[ObjectId],
    ) {
        remember_looked_library_cards(self, viewer, cards)
    }

    /// Identities this seat knows in other owners' hands, one row per known
    /// copy: every publicly known copy, and those it alone looked at.
    #[inline]
    pub(crate) fn known_hand_rows(
        &self,
        viewer: PlayerId,
    ) -> Result<Vec<(PlayerId, String)>, String> {
        known_hand_rows(self, viewer)
    }

    /// Publicly known identities in hand, one row per known copy. No
    /// targetable handle or hand position is disclosed.
    #[inline]
    pub fn publicly_searched_hand(
        &self,
        viewer: PlayerId,
    ) -> Result<Vec<(PlayerId, String)>, String> {
        publicly_searched_hand(self, viewer)
    }
}

#[inline]
fn remember_looked_library_cards(txn: &mut RulesTxn, viewer: PlayerId, cards: &[ObjectId]) {
    txn.state.knowledge.visibility[viewer.0 as usize]
        .looked_library
        .extend(cards.iter().copied());
}

fn known_hand_cards(txn: &RulesTxn) -> Vec<ObjectId> {
    let owners: BTreeSet<PlayerId> = txn
        .state
        .knowledge
        .visibility
        .iter()
        .flat_map(|k| k.revealed_hand.keys().chain(k.looked_hand.keys()).copied())
        .collect();
    if owners.is_empty() {
        return vec![];
    }
    txn.state
        .rules
        .objects
        .values()
        .filter(|o| matches!(o.zone, Zone::Hand { owner } if owners.contains(&owner)))
        .map(|o| o.id)
        .collect()
}
fn forget_departed_hand_cards(txn: &mut RulesTxn, before: Vec<ObjectId>) -> Result<(), String> {
    if txn
        .state
        .knowledge
        .visibility
        .iter()
        .all(|k| k.revealed_hand.is_empty() && k.looked_hand.is_empty())
    {
        return Ok(());
    }
    let mut departures = vec![];
    for id in before {
        let current = txn.state.rules.objects.get(&id.card);
        if current.is_some_and(|o| o.id == id && matches!(o.zone, Zone::Hand { .. })) {
            continue;
        }
        let card = txn
            .state
            .rules
            .cards
            .get(&id.card)
            .ok_or("missing hand card")?;
        let public = current.is_some_and(|o| {
            !matches!(o.zone, Zone::Hand { .. } | Zone::Library { .. })
                && o.exiled_face_down.is_none()
                && o.face_down.is_none()
        });
        departures.push((card.owner, public.then(|| card.oracle_id.clone())));
    }
    let live: [bool; 4] = std::array::from_fn(|p| txn.is_live(PlayerId(p as u8)));
    let needs_forget = |memory: &BTreeMap<PlayerId, BTreeMap<String, u32>>| {
        if memory.is_empty() {
            return false;
        }
        if memory
            .iter()
            .any(|(owner, rows)| rows.is_empty() || !live[owner.0 as usize])
        {
            return true;
        }
        departures.iter().any(|(owner, identity)| {
            memory.get(owner).is_some_and(|rows| match identity {
                Some(oracle) => rows.contains_key(oracle),
                None => !rows.is_empty(),
            })
        })
    };
    // CR 701.20e: what one seat looked at is consumed by the same rule.
    let forget = |memory: &mut BTreeMap<PlayerId, BTreeMap<String, u32>>| {
        for (owner, identity) in &departures {
            let Some(rows) = memory.get_mut(owner) else {
                continue;
            };
            match identity {
                Some(oracle) => {
                    if let Some(n) = rows.get_mut(oracle) {
                        *n -= 1;
                    }
                }
                None => rows.values_mut().for_each(|n| *n -= 1),
            }
            rows.retain(|_, n| *n > 0);
        }
        memory.retain(|owner, rows| !rows.is_empty() && live[owner.0 as usize]);
    };
    for knowledge in &mut txn.state.knowledge.visibility {
        let change_revealed = needs_forget(&knowledge.revealed_hand);
        let change_looked = needs_forget(&knowledge.looked_hand);
        if change_revealed {
            forget(&mut knowledge.revealed_hand);
        }
        if change_looked {
            forget(&mut knowledge.looked_hand);
        }
    }
    Ok(())
}
fn known_hand_count(txn: &RulesTxn, card: CardId) -> u32 {
    let Some(physical) = txn.state.rules.cards.get(&card) else {
        return 0;
    };
    txn.state.knowledge.visibility[0]
        .revealed_hand
        .get(&physical.owner)
        .and_then(|rows| rows.get(&physical.oracle_id))
        .copied()
        .unwrap_or(0)
}
fn restore_known_hand_copy(txn: &mut RulesTxn, card: CardId) {
    let physical = &txn.state.rules.cards[&card];
    let (owner, oracle) = (physical.owner, physical.oracle_id.clone());
    for knowledge in &mut txn.state.knowledge.visibility {
        *knowledge
            .revealed_hand
            .entry(owner)
            .or_default()
            .entry(oracle.clone())
            .or_default() += 1;
    }
}
fn remember_revealed_hand(
    txn: &mut RulesTxn,
    owner: PlayerId,
    cards: &[ObjectId],
) -> Result<(), String> {
    let mut identities = vec![];
    for id in cards {
        if txn.zone(*id) != Some(Zone::Hand { owner }) {
            return Err("revealed hand memory outside its owner's hand".into());
        }
        identities.push(txn.card_definition(id.card)?.oracle_id.clone());
    }
    for knowledge in &mut txn.state.knowledge.visibility {
        let rows = knowledge.revealed_hand.entry(owner).or_default();
        for oracle in &identities {
            *rows.entry(oracle.clone()).or_default() += 1;
        }
    }
    if let Some(events) = &mut txn.table_events {
        events.name_moved(cards);
    }
    Ok(())
}
fn remember_looked_hand_cards(
    txn: &mut RulesTxn,
    viewer: PlayerId,
    owner: PlayerId,
    cards: &[ObjectId],
) -> Result<(), String> {
    if viewer == owner {
        return Err("a player's own hand is never looked-at memory".into());
    }
    let mut seen = BTreeMap::<String, u32>::new();
    for id in cards.iter().collect::<BTreeSet<_>>() {
        if txn.zone(*id) != Some(Zone::Hand { owner }) {
            return Err("looked-at hand card outside its owner's hand".into());
        }
        *seen
            .entry(txn.card_definition(id.card)?.oracle_id.clone())
            .or_default() += 1;
    }
    let rows = txn.state.knowledge.visibility[viewer.0 as usize]
        .looked_hand
        .entry(owner)
        .or_default();
    for (oracle, count) in seen {
        let known = rows.entry(oracle).or_default();
        *known = (*known).max(count);
    }
    Ok(())
}
fn known_hand_rows(txn: &RulesTxn, viewer: PlayerId) -> Result<Vec<(PlayerId, String)>, String> {
    let seat = txn
        .state
        .knowledge
        .visibility
        .get(viewer.0 as usize)
        .ok_or("invalid viewer")?;
    if seat.revealed_hand.is_empty()
        && seat.looked_hand.is_empty()
        && txn
            .state
            .knowledge
            .visibility
            .iter()
            .all(|other| other.revealed_hand.is_empty())
    {
        return Ok(vec![]);
    }
    let mut counts = BTreeMap::<(PlayerId, String), u32>::new();
    for (owner, oracle) in txn.publicly_searched_hand(viewer)? {
        *counts.entry((owner, oracle)).or_default() += 1;
    }
    let looked = &txn.state.knowledge.visibility[viewer.0 as usize].looked_hand;
    for (owner, rows) in looked {
        for (oracle, known) in rows {
            let count = counts.entry((*owner, oracle.clone())).or_default();
            *count = (*count).max(*known);
        }
    }
    Ok(counts
        .into_iter()
        .flat_map(|(row, count)| std::iter::repeat_n(row, count as usize))
        .collect())
}
fn remember_revealed_hand_cards(
    txn: &mut RulesTxn,
    owner: PlayerId,
    cards: &[ObjectId],
) -> Result<(), String> {
    let mut revealed = BTreeMap::<String, u32>::new();
    for id in cards.iter().collect::<BTreeSet<_>>() {
        if txn.zone(*id) != Some(Zone::Hand { owner }) {
            return Err("revealed hand card outside its owner's hand".into());
        }
        *revealed
            .entry(txn.card_definition(id.card)?.oracle_id.clone())
            .or_default() += 1;
    }
    for knowledge in &mut txn.state.knowledge.visibility {
        let rows = knowledge.revealed_hand.entry(owner).or_default();
        for (oracle, count) in &revealed {
            let known = rows.entry(oracle.clone()).or_default();
            *known = (*known).max(*count);
        }
    }
    Ok(())
}
fn publicly_searched_hand(
    txn: &RulesTxn,
    viewer: PlayerId,
) -> Result<Vec<(PlayerId, String)>, String> {
    let k = txn
        .state
        .knowledge
        .visibility
        .get(viewer.0 as usize)
        .ok_or("invalid viewer")?;
    // Every reveal and departure is public, so every seat counts alike.
    if txn
        .state
        .knowledge
        .visibility
        .iter()
        .any(|other| other.revealed_hand != k.revealed_hand)
    {
        return Err("revealed hand memory differs between seats".into());
    }
    let mut cards = vec![];
    for (owner, rows) in &k.revealed_hand {
        if !txn.is_live(*owner) {
            return Err("revealed hand memory of a departed owner".into());
        }
        for (oracle, known) in rows {
            // The minimum count never exceeds the copies actually there.
            if *known == 0 || *known > held_in_hand(txn, *owner, oracle) {
                return Err("stale revealed hand memory".into());
            }
            cards.extend(std::iter::repeat_n(
                (*owner, oracle.clone()),
                *known as usize,
            ));
        }
    }
    cards.sort();
    Ok(cards)
}
