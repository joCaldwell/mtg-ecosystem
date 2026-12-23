//! Shared library search bounds, battlefield entry and hidden projection.
//! CR 401.2, 701.23a: a search offers matching cards in object order,
//! independent of library position. Only its chooser sees the searched
//! library. Entry questions and commits share the same rules transactions
//! as evaluated moves (CR 303.4f-g, 614.1c, 614.12).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::super::*;
use crate::engine::battlefield_entry::EntryChoice;
use crate::engine::faces::EnteringFace;
use mtg_contracts::kir::{CounterKind, SearchGroup, SearchSpec, SelectionZone};
mod search_group;

/// The bounds of a search: the cards that may be found, in object order, and
/// how many must and may be found (CR 701.23b, d).
pub(in crate::engine) struct SearchBounds {
    pub candidates: Vec<ObjectId>,
    pub minimum: usize,
    pub maximum: usize,
    /// The number of cards in the searched library or chosen-from hand.
    pub library: usize,
    /// The zone is public, so only an open choice is asked.
    pub public: bool,
}

impl SearchBounds {
    /// CR 701.23a: the searcher looks at every card of a non-empty library,
    /// even when none matches. Only a search that must find every card,
    /// including an empty library, has nothing to decide. A hand choice is
    /// likewise asked whenever the hand holds a card the choice may leave,
    /// so no other seat learns whether a card matched (CR 402.3). A
    /// graveyard choice is asked only when it leaves something to decide.
    pub fn needs_choice(&self, ordered: bool) -> bool {
        // CR 401.4: taking the entire hand still leaves its order to decide.
        if ordered && self.maximum > 1 {
            return true;
        }
        if self.public {
            return self.minimum < self.candidates.len();
        }
        self.library > 0
            && (self.minimum < self.candidates.len() || self.candidates.len() < self.library)
    }
}

/// What a battlefield search asks next (CR 303.4f, 614.1c). A token copy
/// asks the same questions while it is created (CR 614.12a, 707.5).
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "question", rename_all = "snake_case", deny_unknown_fields)]
pub enum EntryQuestion {
    /// The host a found Aura enters attached to.
    Attach {
        aura: ObjectId,
        hosts: Vec<AttachmentHost>,
    },
    /// Whether to pay a found entrant's entry life cost.
    Pay { entrant: ObjectId },
    /// Which hand card, if any, to reveal for a found entrant.
    Reveal {
        entrant: ObjectId,
        cards: Vec<ObjectId>,
    },
    /// CR 614.12a: what a player gives an entrant so that it enters.
    Give {
        entrant: ObjectId,
        objects: Vec<ObjectId>,
        cost: mtg_contracts::ChosenObjectCost,
        optional: bool,
    },
    /// CR 508.4: what an entrant put onto the battlefield attacking attacks.
    Attack {
        entrant: ObjectId,
        defenders: Vec<AttackDefender>,
    },
}

/// The answer to one [`EntryQuestion`].
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "entry", rename_all = "snake_case", deny_unknown_fields)]
pub enum EntryAnswer {
    Attach { host: AttachmentHost },
    Pay { pays: bool },
    Reveal { card: Option<ObjectId> },
    Give { objects: Vec<ObjectId> },
    Attack { defender: AttackDefender },
}

/// CR 701.20a, 614.12: each asked entrant's reveal, `None` when declined.
pub(in crate::engine) type EntryReveals = Vec<(ObjectId, Option<ObjectId>)>;

impl RulesTxn {
    /// CR 701.23a-d: the cards of `player`'s library matching the search's
    /// printed characteristics, and the found-card bounds.
    #[inline]
    pub(in crate::engine) fn search_bounds(
        &self,
        player: PlayerId,
        search: &SearchSpec,
        maximum: u32,
    ) -> Result<SearchBounds, String> {
        search_bounds(self, player, search, maximum)
    }

    /// CR 107.1b, 701.23d: an evaluated search count. A negative count finds
    /// nothing; a count beyond any library is as many as possible.
    #[inline]
    pub(in crate::engine) fn search_count(count: &Quantity) -> u32 {
        search_count(count)
    }

    /// The zone of `player` a search or card choice selects from.
    #[inline]
    fn selection_zone(from: SelectionZone, player: PlayerId) -> Zone {
        selection_zone(from, player)
    }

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
        foreign: Option<PlayerId>,
        entering: EnteringFace,
    ) -> Result<Vec<(ObjectId, Option<AttachmentHost>)>, String> {
        search_entrants(self, found, hosts, foreign, entering)
    }

    /// The next entry question of a battlefield search: first each found
    /// Aura's host, in object order (CR 303.4f; an Aura with no legal host
    /// is never asked and stays in the library, CR 303.4g), then each
    /// entrant whose entry life cost its controller can still pay after
    /// the payments already chosen (CR 119.4, 614.1c), then each entrant
    /// with an entry reveal, whether or not a hand card matches (CR
    /// 701.20a). `hosts`, `paid` and `revealed` must be exactly the answers
    /// given so far, in that order; `foreign` is the controller the cards
    /// enter under when it is not their owner.
    #[allow(clippy::too_many_arguments)]
    #[inline]
    pub(in crate::engine) fn next_entry_question(
        &self,
        player: PlayerId,
        found: &[ObjectId],
        hosts: &[(ObjectId, AttachmentHost)],
        paid: &[(ObjectId, bool)],
        revealed: &[(ObjectId, Option<ObjectId>)],
        foreign: Option<PlayerId>,
        entering: EnteringFace,
    ) -> Result<Option<EntryQuestion>, String> {
        next_entry_question(
            self, player, found, hosts, paid, revealed, foreign, entering,
        )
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
    /// `player`'s control or the `foreign` controller's for cards `player`
    /// does not own. Chosen entry life payments precede the one simultaneous
    /// entry, and the revealed hand cards stay publicly known. `extra`
    /// occurrences join the same event.
    #[allow(clippy::too_many_arguments)]
    #[inline]
    pub(crate) fn commit_entry_group(
        &mut self,
        cause: BatchCause,
        payer: Option<PlayerId>,
        entering: &[(ObjectId, Option<AttachmentHost>)],
        entry: (bool, Option<EntryAttack>, EnteringFace),
        counters: &[(CounterKind, Quantity)],
        foreign: Option<PlayerId>,
        paid: &[(ObjectId, bool)],
        revealed: &[(ObjectId, Option<ObjectId>)],
        extra: Vec<ProposedEvent>,
    ) -> Result<CommittedBatch, String> {
        commit_entry_group(
            self, cause, payer, entering, entry, counters, foreign, paid, revealed, extra,
        )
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

    /// The looked-at cards outside `chosen`, top first.
    #[inline]
    pub(in crate::engine) fn rest(looked: &[ObjectId], chosen: &[ObjectId]) -> Vec<ObjectId> {
        rest(looked, chosen)
    }

    /// CR 701.20a/e: a printed reveal before a pending choice publishes
    /// only the revealed cards' Oracle identities, without positions.
    #[inline]
    pub(in crate::engine) fn revealed_library_cards(
        &self,
    ) -> Result<Vec<(PlayerId, String)>, String> {
        revealed_library_cards(self)
    }

    #[inline]
    fn revealed_library_identities(
        &self,
        player: PlayerId,
        found: &[ObjectId],
    ) -> Result<Vec<(PlayerId, String)>, String> {
        revealed_library_identities(self, player, found)
    }

    #[inline]
    pub(in crate::engine) fn active_private_library_prefix(
        &self,
    ) -> Option<(PlayerId, &[ObjectId])> {
        active_private_library_prefix(self)
    }

    /// A library card the viewer is choosing among right now.
    #[inline]
    pub(in crate::engine) fn library_choice_visible(
        &self,
        viewer: PlayerId,
        object: ObjectId,
    ) -> bool {
        library_choice_visible(self, viewer, object)
    }

    /// CR 701.22a, 701.25a: the looked-at cards are distinct cards of the
    /// chooser's own library, at least one and at most the printed amount;
    /// this holds even after the chooser left with that library.
    #[inline]
    pub(in crate::engine) fn valid_looked(
        &self,
        frame: &Resolving,
        player: PlayerId,
        looked: &[ObjectId],
        amount: &mtg_contracts::kir::Amount,
    ) -> Result<bool, String> {
        valid_looked(self, frame, player, looked, amount)
    }

    /// Distinct members of `looked`.
    #[inline]
    pub(in crate::engine) fn subset(looked: &[ObjectId], chosen: &[ObjectId]) -> bool {
        subset(looked, chosen)
    }

    #[inline]
    pub(in crate::engine) fn same_cards(left: &[ObjectId], right: &[ObjectId]) -> bool {
        same_cards(left, right)
    }
}

fn search_count(count: &Quantity) -> u32 {
    if count.is_negative() {
        0
    } else {
        count.to_u32().unwrap_or(u32::MAX)
    }
}
fn search_bounds(
    txn: &RulesTxn,
    player: PlayerId,
    search: &SearchSpec,
    maximum: u32,
) -> Result<SearchBounds, String> {
    let mut candidates = match search.from {
        SelectionZone::Library => txn
            .state
            .rules
            .libraries
            .get(&player)
            .into_iter()
            .flatten()
            .map(|card| txn.object_id(*card).ok_or("missing library card"))
            .collect::<Result<Vec<_>, _>>()?,
        // CR 400.1: the chooser's own hand or graveyard, in object order.
        SelectionZone::Hand | SelectionZone::Graveyard => {
            let zone = RulesTxn::selection_zone(search.from, player);
            txn.state
                .rules
                .objects
                .values()
                .filter(|object| object.zone == zone)
                .map(|object| object.id)
                .collect()
        }
    };
    let library = candidates.len();
    candidates.retain(|id| {
        txn.current(*id).is_ok_and(|object| {
            let facts = txn.object_facts(object);
            crate::query::matches_pred(&facts, player, &search.filter).is_yes()
                && match &search.group {
                    Some(SearchGroup::Separate { slots }) => slots
                        .iter()
                        .any(|slot| crate::query::matches_pred(&facts, player, slot).is_yes()),
                    Some(SearchGroup::DifferentNames | SearchGroup::SharedLandType) | None => true,
                }
        })
    });
    // The order of a library is hidden even from the searcher.
    candidates.sort();
    // CR 608.2h: the caller's maximum was determined once, when the search
    // began, even when counted.
    let maximum = maximum as usize;
    // CR 701.23b, d: a library search for a stated quality may fail to
    // find. A hand or graveyard choice takes as many as it can unless
    // it is optional (CR 608.2d).
    let minimum = match search.from {
        SelectionZone::Library if search.group.is_some() || !search.filter.0.is_empty() => 0,
        SelectionZone::Hand | SelectionZone::Graveyard if search.optional => 0,
        _ => maximum.min(candidates.len()),
    };
    Ok(SearchBounds {
        maximum: maximum.min(candidates.len()),
        candidates,
        minimum,
        library,
        public: search.from == SelectionZone::Graveyard,
    })
}
fn selection_zone(from: SelectionZone, player: PlayerId) -> Zone {
    match from {
        SelectionZone::Library => Zone::Library { owner: player },
        SelectionZone::Hand => Zone::Hand { owner: player },
        SelectionZone::Graveyard => Zone::Graveyard { owner: player },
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
    if !characteristics.has_supported_aura_subtypes() {
        return Ok(None);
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
    foreign: Option<PlayerId>,
    entering: EnteringFace,
) -> Result<Vec<(ObjectId, Option<AttachmentHost>)>, String> {
    let mut entrants = vec![];
    for object in found {
        let Some(entrant) = faces::entrant(txn, *object, entering)? else {
            continue;
        };
        match txn.entry_hosts(entrant, foreign)? {
            None => entrants.push((*object, None)),
            // CR 303.4g: a chosen host that has since left (its
            // controller conceded) leaves the Aura in its original zone.
            Some(legal) => {
                if let Some((_, host)) = hosts.iter().find(|(aura, _)| aura == object)
                    && legal.contains(host)
                {
                    entrants.push((*object, Some(*host)));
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
    foreign: Option<PlayerId>,
    entering: EnteringFace,
) -> Result<Option<EntryQuestion>, String> {
    let entrant = |object: ObjectId| {
        faces::entrant(txn, object, entering)?.ok_or_else(|| "entrant has no face".to_owned())
    };
    let mut attached = hosts.iter().peekable();
    for object in found {
        let Some(aura) = faces::entrant(txn, *object, entering)? else {
            continue;
        };
        let Some(legal) = txn.entry_hosts(aura, foreign)? else {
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
    for (object, _) in txn.search_entrants(found, hosts, foreign, entering)? {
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
    for (object, _) in txn.search_entrants(found, hosts, foreign, entering)? {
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
        if !printed.has_supported_aura_subtypes() {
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
    (tapped, attacking, face): (bool, Option<EntryAttack>, EnteringFace),
    counters: &[(CounterKind, Quantity)],
    foreign: Option<PlayerId>,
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
    let mut overrides = vec![];
    let mut payments = vec![];
    let mut shown = BTreeMap::<PlayerId, Vec<ObjectId>>::new();
    for (object, host) in entering {
        // CR 110.2a: a card enters under the control of the player the
        // effect has put it onto the battlefield; with none named, its owner.
        let owner = txn.state.rules.cards[&object.card].owner;
        let player = payer.unwrap_or(owner);
        let mut controller = foreign.filter(|p| owner != *p);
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
        EntryQuestion::Give { objects, cost, .. } => {
            let count = cost.fixed_count().unwrap_or_default() as usize;
            let reason = match cost.action {
                mtg_contracts::ChosenCostAction::Discard => Reason::ResolveDiscard,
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
        (EntryQuestion::Pay { .. }, EntryAnswer::Pay { .. }) => true,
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
                    || *optional && given.is_empty())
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
fn rest(looked: &[ObjectId], chosen: &[ObjectId]) -> Vec<ObjectId> {
    looked
        .iter()
        .filter(|o| !chosen.contains(o))
        .copied()
        .collect()
}
fn revealed_library_cards(txn: &RulesTxn) -> Result<Vec<(PlayerId, String)>, String> {
    match txn.revealed_search_cards()? {
        Some((player, found)) => txn.revealed_library_identities(player, found),
        None => Ok(vec![]),
    }
}
fn revealed_library_identities(
    txn: &RulesTxn,
    player: PlayerId,
    found: &[ObjectId],
) -> Result<Vec<(PlayerId, String)>, String> {
    let mut revealed = found
        .iter()
        .map(|object| Ok((player, txn.card_definition(object.card)?.oracle_id.clone())))
        .collect::<Result<Vec<_>, String>>()?;
    revealed.sort();
    Ok(revealed)
}
fn active_private_library_prefix(txn: &RulesTxn) -> Option<(PlayerId, &[ObjectId])> {
    txn.active_kernel_task()?
        .private_library_prefix()
        .filter(|(chooser, _)| txn.is_live(*chooser))
}
fn library_choice_visible(txn: &RulesTxn, viewer: PlayerId, object: ObjectId) -> bool {
    if let Some((chooser, pool)) = txn.active_private_library_prefix() {
        return chooser == viewer && pool.contains(&object);
    }
    txn.search_library_visible(viewer, object)
}
fn valid_looked(
    txn: &RulesTxn,
    frame: &Resolving,
    player: PlayerId,
    looked: &[ObjectId],
    amount: &mtg_contracts::kir::Amount,
) -> Result<bool, String> {
    let amount = txn.kernel_amount(frame, amount)?;
    let count = Quantity::from(i64::try_from(looked.len()).map_err(|_| "look limit")?);
    Ok(!looked.is_empty()
            && count <= amount
            // Distinct physical cards: two incarnations are one card.
            && looked.iter().map(|o| o.card).collect::<BTreeSet<_>>().len() == looked.len()
            && looked.iter().all(|o| {
                txn.state
                    .rules
                    .cards
                    .get(&o.card)
                    .is_some_and(|card| card.owner == player)
            }))
}
fn subset(looked: &[ObjectId], chosen: &[ObjectId]) -> bool {
    chosen.iter().collect::<BTreeSet<_>>().len() == chosen.len()
        && chosen.iter().all(|o| looked.contains(o))
}
fn same_cards(left: &[ObjectId], right: &[ObjectId]) -> bool {
    left.len() == right.len()
        && left.iter().collect::<BTreeSet<_>>() == right.iter().collect::<BTreeSet<_>>()
}
