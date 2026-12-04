//! CR 109.5, 400.7, 608.2c/h, 701.22a-d, 701.25a-d. Looking and same-zone ordering
//! never create successor incarnations or a priority window.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use mtg_contracts::kir::LibraryPartitionDestination;

impl RulesTxn {
    /// CR 111.6–8, 121.1, 704.5d–e: a tucked token or spell copy can stay
    /// in the library zone until state-based actions, with no card to draw.
    #[inline]
    pub(super) fn top_library_card(&self, player: PlayerId) -> Option<CardId> {
        top_library_card(self, player)
    }

    #[inline]
    pub(crate) fn library_prefix(
        &self,
        player: PlayerId,
        amount: &Quantity,
    ) -> Result<Vec<ObjectId>, String> {
        library_prefix(self, player, amount)
    }

    /// CR 111.6, 121.1: a noncard object temporarily in the library does
    /// not occupy a card's place in an instruction to look at N cards.
    #[inline]
    pub(crate) fn library_cards_prefix(
        &self,
        player: PlayerId,
        amount: &Quantity,
    ) -> Result<Vec<ObjectId>, String> {
        library_cards_prefix(self, player, amount)
    }
}

fn top_library_card(txn: &RulesTxn, player: PlayerId) -> Option<CardId> {
    txn.state
        .rules
        .libraries
        .get(&player)?
        .iter()
        .copied()
        .find(|card| !txn.state.rules.tokens.contains_key(card))
}
fn library_prefix(
    txn: &RulesTxn,
    player: PlayerId,
    amount: &Quantity,
) -> Result<Vec<ObjectId>, String> {
    if amount.is_negative() {
        return Err("negative library prefix amount".into());
    }
    let mut looked = vec![];
    for (index, card) in txn
        .state
        .rules
        .libraries
        .get(&player)
        .into_iter()
        .flatten()
        .enumerate()
    {
        if Quantity::from(i64::try_from(index).map_err(|_| "library prefix index limit")?)
            >= *amount
        {
            break;
        }
        let object = txn.object_id(*card).ok_or("missing library prefix card")?;
        if txn.current(object)?.zone != (Zone::Library { owner: player }) {
            return Err("library prefix zone invariant".into());
        }
        looked.push(object);
    }
    Ok(looked)
}
fn library_cards_prefix(
    txn: &RulesTxn,
    player: PlayerId,
    amount: &Quantity,
) -> Result<Vec<ObjectId>, String> {
    let maximum = amount.to_u32().ok_or("invalid inspected library count")? as usize;
    txn.state
        .rules
        .libraries
        .get(&player)
        .into_iter()
        .flatten()
        .filter(|card| !txn.state.rules.tokens.contains_key(card))
        .take(maximum)
        .map(|card| {
            let object = txn
                .object_id(*card)
                .ok_or("missing inspected library card")?;
            if txn.zone(object) != Some(Zone::Library { owner: player }) {
                return Err("inspected card is outside that library".into());
            }
            Ok(object)
        })
        .collect()
}

impl RulesTxn {
    #[inline]
    fn library_is_empty(&self, player: PlayerId) -> bool {
        library_is_empty(self, player)
    }

    /// The chooser's memory of the cards they put back, top first.
    #[inline]
    fn remembered(&self, cards: &[ObjectId], tag: &str) -> Result<Vec<RememberedCard>, String> {
        remembered(self, cards, tag)
    }

    /// `top` and `bottom` partition `looked` exactly, without repetition.
    #[inline]
    fn library_partition(looked: &[ObjectId], parts: [&[ObjectId]; 2]) -> Result<(), String> {
        library_partition(looked, parts)
    }

    /// CR 401.2, 701.20e: reorder exactly the privately looked-at
    /// prefix. Only the chooser remembers the resulting order.
    #[inline]
    pub(super) fn apply_library_top_reorder(
        &mut self,
        player: PlayerId,
        looked: &[ObjectId],
        top: &[ObjectId],
    ) -> Result<EventFacts, String> {
        apply_library_top_reorder(self, player, looked, top)
    }

    /// CR 701.22a-d, 701.25a-d: settle both parts of the private prefix.
    #[inline]
    pub(super) fn apply_library_partition(
        &mut self,
        player: PlayerId,
        looked: &[ObjectId],
        top: &[ObjectId],
        selected: &[ObjectId],
        destination: LibraryPartitionDestination,
        movement: events::MoveContext<'_>,
    ) -> Result<EventFacts, String> {
        apply_library_partition(self, player, looked, top, selected, destination, movement)
    }

    #[inline]
    pub(in crate::engine) fn remember_library_order(
        &mut self,
        player: PlayerId,
        top: &[ObjectId],
    ) -> Result<(), String> {
        remember_library_order(self, player, top)
    }

    #[inline]
    pub(super) fn apply_library_prefix_to_bottom(
        &mut self,
        player: PlayerId,
        looked: &[ObjectId],
        bottom: &[ObjectId],
        random: bool,
    ) -> Result<EventFacts, String> {
        apply_library_prefix_to_bottom(self, player, looked, bottom, random)
    }

    /// Use a seat-local stream for the private permutation. This is not a
    /// whole-library shuffle (CR 701.24a) and does not increment that history.
    #[inline]
    pub(super) fn randomize_library_remainder(
        &mut self,
        player: PlayerId,
        cards: &mut [ObjectId],
    ) -> Result<(), String> {
        randomize_library_remainder(self, player, cards)
    }

    /// CR 701.24a-b: randomize the library with the seeded Fisher-Yates
    /// stream, excluding the found card on a search that puts it on top.
    #[inline]
    pub(super) fn apply_library_shuffle(
        &mut self,
        player: PlayerId,
        found: Option<ObjectId>,
    ) -> Result<EventFacts, String> {
        apply_library_shuffle(self, player, found)
    }

    /// CR 701.23e: every player sees the found cards, still in `player`'s
    /// library, before they move. The search records what stays known.
    #[inline]
    pub(super) fn apply_found_reveal(
        &mut self,
        player: PlayerId,
        objects: &[ObjectId],
    ) -> Result<EventFacts, String> {
        apply_found_reveal(self, player, objects)
    }
}

fn library_is_empty(txn: &RulesTxn, player: PlayerId) -> bool {
    txn.state
        .rules
        .libraries
        .get(&player)
        .is_none_or(|cards| cards.is_empty())
}
fn remembered(
    txn: &RulesTxn,
    cards: &[ObjectId],
    tag: &str,
) -> Result<Vec<RememberedCard>, String> {
    cards
        .iter()
        .enumerate()
        .map(|(i, o)| {
            Ok(RememberedCard {
                memory_ref: format!("{tag}-{i}"),
                oracle_id: txn
                    .state
                    .rules
                    .cards
                    .get(&o.card)
                    .ok_or("library memory source")?
                    .oracle_id
                    .clone(),
            })
        })
        .collect()
}
fn library_partition(looked: &[ObjectId], parts: [&[ObjectId]; 2]) -> Result<(), String> {
    let chosen: BTreeSet<_> = parts.iter().flat_map(|p| p.iter()).collect();
    if parts[0].len() + parts[1].len() != looked.len()
        || chosen.len() != looked.len()
        || looked.iter().any(|o| !chosen.contains(o))
    {
        return Err("library partition differs from the looked cards".into());
    }
    Ok(())
}
fn apply_library_top_reorder(
    txn: &mut RulesTxn,
    player: PlayerId,
    looked: &[ObjectId],
    top: &[ObjectId],
) -> Result<EventFacts, String> {
    let count = Quantity::from(i64::try_from(looked.len()).map_err(|_| "look limit")?);
    if !txn.is_live(player) || looked.is_empty() || txn.library_prefix(player, &count)? != looked {
        return Err("invalid private library prefix".into());
    }
    RulesTxn::library_partition(looked, [top, &[]])?;
    let library = txn
        .rules_mut()
        .libraries
        .get_mut(&player)
        .ok_or("missing library")?;
    for (slot, object) in library.iter_mut().zip(top) {
        *slot = object.card;
    }
    txn.remember_library_order(player, top)?;
    Ok(EventFacts {
        player: Some(player),
        library: Some(LibraryChange {
            prefix: Some(LibraryPrefixChange::Top {
                looked: looked.to_vec(),
                top: top.to_vec(),
            }),
            ..Default::default()
        }),
        ..Default::default()
    })
}
fn apply_library_partition(
    txn: &mut RulesTxn,
    player: PlayerId,
    looked: &[ObjectId],
    top: &[ObjectId],
    selected: &[ObjectId],
    destination: LibraryPartitionDestination,
    movement: events::MoveContext<'_>,
) -> Result<EventFacts, String> {
    let amount = Quantity::from(i64::try_from(looked.len()).map_err(|_| "library prefix limit")?);
    if !txn.is_live(player)
        || (looked.is_empty() && !txn.library_is_empty(player))
        || txn.library_prefix(player, &amount)? != looked
    {
        return Err("invalid partitioned library prefix".into());
    }
    RulesTxn::library_partition(looked, [top, selected])?;
    let to_graveyard = destination == LibraryPartitionDestination::Graveyard;
    let mut movements = vec![];
    let bottom = if to_graveyard { &[][..] } else { selected };
    if !looked.is_empty() {
        let library = txn
            .rules_mut()
            .libraries
            .get_mut(&player)
            .ok_or("missing partitioned library")?;
        let rest = library.split_off(looked.len());
        // Leave graveyard-bound cards just below the retained prefix
        // until the zone changes remove their exact incarnations.
        let departing = if to_graveyard { selected } else { &[][..] };
        *library = top
            .iter()
            .chain(departing)
            .map(|object| object.card)
            .chain(rest)
            .chain(bottom.iter().map(|object| object.card))
            .collect();
        if to_graveyard {
            movements = txn.move_library_cards_to_graveyard(player, departing, movement)?;
        }
        let sequence = txn.state.knowledge.visibility[player.0 as usize]
            .own_knowledge
            .len();
        let top = txn.remembered(top, &format!("memory-{sequence}-top"))?;
        let action = if to_graveyard {
            OwnKnowledgeAction::Surveil { top }
        } else {
            OwnKnowledgeAction::Scry {
                top,
                bottom: txn.remembered(bottom, &format!("memory-{sequence}-bottom"))?,
            }
        };
        txn.remember_library_action(player, action)?;
    }
    Ok(EventFacts {
        movements,
        player: Some(player),
        library: Some(LibraryChange {
            top: top.to_vec(),
            bottom: bottom.to_vec(),
            ..Default::default()
        }),
        ..Default::default()
    })
}
fn remember_library_order(
    txn: &mut RulesTxn,
    player: PlayerId,
    top: &[ObjectId],
) -> Result<(), String> {
    let sequence = txn.state.knowledge.visibility[player.0 as usize]
        .own_knowledge
        .len();
    txn.remember_library_action(
        player,
        OwnKnowledgeAction::LibraryOrdered {
            top: txn.remembered(top, &format!("memory-{sequence}-top"))?,
        },
    )
}
fn apply_library_prefix_to_bottom(
    txn: &mut RulesTxn,
    player: PlayerId,
    looked: &[ObjectId],
    bottom: &[ObjectId],
    random: bool,
) -> Result<EventFacts, String> {
    if !txn.is_live(player) || looked.is_empty() {
        return Err("invalid library prefix for bottom placement".into());
    }
    let n = i64::try_from(looked.len()).map_err(|_| "look limit")?;
    if txn.library_cards_prefix(player, &Quantity::from(n))? != looked {
        return Err("invalid library prefix for bottom placement".into());
    }
    RulesTxn::library_partition(looked, [bottom, &[]])?;
    let mut bottom = bottom.to_vec();
    if random && bottom.len() > 1 {
        txn.randomize_library_remainder(player, &mut bottom)?;
    }
    let cards = txn
        .rules_mut()
        .libraries
        .get_mut(&player)
        .ok_or("missing library")?;
    let remainder: BTreeSet<_> = looked.iter().map(|id| id.card).collect();
    cards.retain(|card| !remainder.contains(card));
    cards.extend(bottom.iter().map(|object| object.card));
    let action = if random && bottom.len() > 1 {
        OwnKnowledgeAction::LibraryBottomRandomized {
            count: bottom.len(),
        }
    } else {
        let sequence = txn.state.knowledge.visibility[player.0 as usize]
            .own_knowledge
            .len();
        OwnKnowledgeAction::LibrarySelected {
            bottom: txn.remembered(&bottom, &format!("memory-{sequence}-bottom"))?,
        }
    };
    txn.remember_library_action(player, action)?;
    Ok(EventFacts {
        player: Some(player),
        library: Some(LibraryChange {
            prefix: Some(LibraryPrefixChange::Bottom {
                looked: looked.to_vec(),
                bottom,
            }),
            ..Default::default()
        }),
        ..Default::default()
    })
}
fn randomize_library_remainder(
    txn: &mut RulesTxn,
    player: PlayerId,
    cards: &mut [ObjectId],
) -> Result<(), String> {
    let random = &mut txn
        .rules_mut()
        .match_state
        .as_mut()
        .ok_or("random library ordering requires a seeded match")?
        .random;
    if random.open.is_some() {
        return Err("random library ordering with an open stream".into());
    }
    let ordinal = &mut random.seat_random[player.0 as usize];
    let stream = setup::stream_id(setup::SEAT_RANDOM, player, *ordinal)?;
    *ordinal += 1;
    for index in (1..cards.len()).rev() {
        let upper = u32::try_from(index + 1).map_err(|_| "library ordering range")?;
        let selected = loop {
            if let Some(selected) = setup::sample_bounded_word(random.word(stream)?, upper) {
                break selected;
            }
        };
        cards.swap(index, selected as usize);
    }
    random.open = None;
    Ok(())
}
fn apply_library_shuffle(
    txn: &mut RulesTxn,
    player: PlayerId,
    found: Option<ObjectId>,
) -> Result<EventFacts, String> {
    if !txn.is_live(player) {
        return Err("departed library shuffle".into());
    }
    if found.is_some_and(|object| txn.zone(object) != Some(Zone::Library { owner: player })) {
        return Err("found card is outside the shuffled library".into());
    }
    let rules = txn.rules_mut();
    let library = rules.libraries.entry(player).or_default();
    if library.len() > capacities::OWNED_LIMIT + capacities::TOKEN_CAPACITY as usize {
        return Err("shuffle library exceeds the physical card and token bound".into());
    }
    if let Some(found) = found {
        let index = library
            .iter()
            .position(|card| *card == found.card)
            .ok_or("found card missing from shuffled library")?;
        library.remove(index);
    }
    // CR 111.6, 701.24a, 707.10: only cards participate in the
    // permutation. Noncard objects stay in the zone until SBAs.
    let positions: Vec<_> = library
        .iter()
        .enumerate()
        .filter_map(|(i, card)| (!rules.tokens.contains_key(card)).then_some(i))
        .collect();
    let state = rules
        .match_state
        .as_mut()
        .ok_or("missing trusted match randomness")?;
    if state.random.open.is_some() {
        return Err("library shuffle with an open random stream".into());
    }
    let ordinal = &mut state.library_shuffles[player.0 as usize];
    let stream = setup::stream_id(setup::LIBRARY_SHUFFLE, player, *ordinal)?;
    for index in (1..positions.len()).rev() {
        let upper = u32::try_from(index + 1).map_err(|_| "shuffle range")?;
        let selected = loop {
            let word = state.random.word(stream)?;
            if let Some(selected) = setup::sample_bounded_word(word, upper) {
                break selected;
            }
        };
        library.swap(positions[index], positions[selected as usize]);
    }
    *ordinal = ordinal
        .checked_add(1)
        .ok_or("public shuffle count overflow")?;
    let count = *ordinal;
    state.random.open = None;
    if let Some(found) = found {
        library.insert(0, found.card);
    }
    txn.remember_library_action(player, OwnKnowledgeAction::Shuffled)?;
    if let Some(found) = found {
        txn.remember_library_order(player, &[found])?;
    }
    Ok(EventFacts {
        player: Some(player),
        library: Some(LibraryChange {
            shuffles: Some(count),
            ..Default::default()
        }),
        ..Default::default()
    })
}
fn apply_found_reveal(
    txn: &mut RulesTxn,
    player: PlayerId,
    objects: &[ObjectId],
) -> Result<EventFacts, String> {
    if objects.is_empty()
        || objects.iter().collect::<BTreeSet<_>>().len() != objects.len()
        || objects
            .iter()
            .any(|o| txn.current(*o).map(|o| o.zone).ok() != Some(Zone::Library { owner: player }))
    {
        return Err("revealed found cards must be in the searcher's library".into());
    }
    Ok(EventFacts {
        player: Some(player),
        objects: objects.to_vec(),
        ..Default::default()
    })
}
