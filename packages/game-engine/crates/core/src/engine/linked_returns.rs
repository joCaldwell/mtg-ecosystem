//! CR 400.7 and 610.3b–d: the source's departure returns only the objects
//! actually exiled, as one event for every simultaneous set of departures.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use kir::{EntryQuestion, EntryReveals};
use mtg_contracts::kir::{Rule, StaticEffect};

/// CR 607.1: the affected object or player, kept on one incarnation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum Kept {
    Exiled(ObjectId),
    Player(PlayerId),
}

fn running(txn: &RulesTxn) -> Option<&StackInstance> {
    txn.entry(txn.kernel_root().ok()?.stack_id).ok()
}

/// CR 607.5: two activations acquired together share a link. The
/// granting path identifies the pair, not either ability's position.
fn borrowed_group(
    entry: Option<&StackInstance>,
    source: ObjectId,
) -> Vec<ability_layers::GrantKey> {
    let Some(entry) = entry.filter(|entry| entry.source == Some(source)) else {
        return Vec::new();
    };
    let mut group = entry.kind.lenders().to_vec();
    for key in &mut group {
        if let ability_layers::GrantKey::Borrowed {
            position: mtg_view::BorrowedPosition::Activated { index },
            ..
        } = key
        {
            *index = 0;
        }
    }
    group
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LinkRow {
    link: u32,
    source: ObjectId,
    kept: Kept,
    /// `None`: the board the game started from says so.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    movement: Option<OccurrenceId>,
    #[serde(
        default,
        skip_serializing_if = "crate::engine::linked_returns::LinkOrigin::printed"
    )]
    origin: LinkOrigin,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) lenders: Vec<ability_layers::GrantKey>,
    /// CR 610.3: the card returns when the source leaves.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    until_leaves: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PendingReturn {
    pub(super) resume: FrameLink,
    links: Vec<LinkRow>,
    hosts: Vec<(ObjectId, AttachmentHost)>,
    paid: Vec<(ObjectId, bool)>,
    revealed: EntryReveals,
}

impl RulesTxn {
    pub(in crate::engine) fn keep_player(
        &mut self,
        link: u32,
        player: PlayerId,
    ) -> Result<(), String> {
        let source = self.entry(self.kernel_root()?.stack_id)?.source_id()?;
        let row = LinkRow {
            link,
            source,
            kept: Kept::Player(player),
            origin: reader(self, source, running(self)),
            lenders: borrowed_group(running(self), source),
            movement: None,
            until_leaves: false,
        };
        if !self.state.rules.linked_exile.contains(&row) {
            self.rules_mut().linked_exile.push(row);
        }
        Ok(())
    }

    pub(in crate::engine) fn linked_players(&self, source: ObjectId, link: u32) -> Vec<PlayerId> {
        let group = reader(self, source, running(self));
        let lenders = borrowed_group(running(self), source);
        self.state
            .rules
            .linked_exile
            .iter()
            .filter_map(|row| {
                let Kept::Player(player) = row.kept else {
                    return None;
                };
                (row.link == link && row.read_by(source, group, &lenders) && self.is_live(player))
                    .then_some(player)
            })
            .collect()
    }

    /// CR 607.2b, 607.2q: keep the actual payment or replacement result.
    pub(in crate::engine) fn keep_moved_cards(
        &mut self,
        before: &RulesTxn,
        occurrence: &OccurrenceResult,
    ) -> Result<(), String> {
        let Some(moved) = &occurrence.actual.movement else {
            return Ok(());
        };
        // CR 607.2q, 400.7: a countered spell leaves no permanent to
        // read its payment. A returned card is a different incarnation.
        if moved.from == Zone::Stack
            && moved.destination == Zone::Battlefield
            && let Some(spell) = before
                .state
                .rules
                .stack
                .iter()
                .find(|s| s.source == Some(moved.previous) && s.kind.is_spell())
            && let Some(receipt) = &spell.payment.receipt
            && !receipt.exiles.is_empty()
            && let Some(link) = before.stack_definition(spell)?.payment_link
        {
            for (card, event) in &receipt.exiles {
                self.link_exile_return(moved.successor, link, *card, Some(event.clone()), false);
            }
        }
        // CR 607.2b, 614.16: only the replacement that sent it to exile.
        if moved.destination == Zone::Exile
            && let Some(key) = moved
                .redirect
                .as_ref()
                .and_then(|r| r.applied.last())
                .and_then(ReplacementKey::as_static)
            && let Some(source) = key.source.object()
            && let Some(held) = before.held_static(key)?
            && let StaticEffect::Rule {
                rule: Rule::Replacement { replacement },
                ..
            } = held.effect()
            && let Some(link) = replacement.link
        {
            for id in moved.landed() {
                self.link_exile_return(source, link, id, Some(occurrence.id.clone()), false);
            }
        }
        Ok(())
    }

    pub(in crate::engine) fn exile_links(
        &self,
    ) -> impl Iterator<Item = (ObjectId, ObjectId, bool)> {
        exile_links(self)
    }

    /// A face change or phasing does not make the source leave (CR 701.27c, 701.28c,
    /// 702.26d). The physical card and incarnation identify this permanent.
    #[inline]
    pub(in crate::engine) fn link_source_on_battlefield(&self, source: ObjectId) -> bool {
        link_source_on_battlefield(self, source)
    }

    #[inline]
    fn linked_card_present(&self, exiled: ObjectId) -> bool {
        linked_card_present(self, exiled)
    }

    #[inline]
    pub fn link_exile_return(
        &mut self,
        source: ObjectId,
        link: u32,
        exiled: ObjectId,
        movement: Option<OccurrenceId>,
        until_leaves: bool,
    ) {
        link_exile_return(self, source, link, exiled, movement, until_leaves)
    }

    /// CR 607.2a, 608.2c: each card `batch` actually put into exile is
    /// linked to the resolving ability's source; one a replacement sent
    /// elsewhere is not.
    #[inline]
    pub(in crate::engine) fn link_exiled_batch(
        &mut self,
        batch: &CommittedBatch,
        link: u32,
    ) -> Result<(), String> {
        link_exiled_batch(self, batch, link)
    }

    /// CR 406.3, 607.2a: see [`Rule::LinkedExileLook`].
    #[inline]
    pub(super) fn grant_linked_looks(&mut self) {
        grant_linked_looks(self)
    }

    #[inline]
    pub(super) fn collect_linked_returns(&mut self) {
        collect_linked_returns(self)
    }

    #[inline]
    pub(super) fn prune_linked_reads(&mut self) {
        prune_linked_reads(self)
    }

    #[inline]
    pub(super) fn release_linked_exile(&mut self, source: ObjectId) {
        release_linked_exile(self, source)
    }

    /// No priority, state-based actions, or trigger placement between the
    /// departure and the return's entry procedure.
    #[inline]
    pub(super) fn schedule_linked_return(&mut self) {
        schedule_linked_return(self)
    }

    #[inline]
    fn next_linked_entry_question(
        &self,
        group: &PendingReturn,
    ) -> Result<Option<(PlayerId, EntryQuestion)>, String> {
        next_linked_entry_question(self, group)
    }

    #[inline]
    pub(in crate::engine) fn linked_return_request(
        &self,
        group: &PendingReturn,
    ) -> Result<Option<Decision<Rules>>, String> {
        linked_return_request(self, group)
    }

    #[inline]
    pub(super) fn linked_return_step(&mut self, group: PendingReturn) -> Result<(), String> {
        linked_return_step(self, group)
    }

    #[inline]
    pub(super) fn validate_linked_returns(&self) -> Result<(), String> {
        validate_linked_returns(self)
    }
}

fn exile_links(txn: &RulesTxn) -> impl Iterator<Item = (ObjectId, ObjectId, bool)> {
    let links = txn.state.rules.linked_exile.iter();
    links.filter_map(|link| Some((link.source, link.exiled()?, link.until_leaves)))
}

/// CR 607.5, 707.7: a fresh copy of even the same face is a new
/// set of links. A covered copy can resume when its replacement ends.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(in crate::engine) enum LinkOrigin {
    #[default]
    Printed,
    Entry,
    TimedEntry,
    Effect(EffectId),
    Borrowed {
        face: copiable_identity::ValuesKey,
        effect: Option<EffectId>,
    },
}

impl LinkOrigin {
    pub(super) fn printed(&self) -> bool {
        *self == Self::Printed
    }
}

pub(in crate::engine) fn origin(txn: &RulesTxn, source: ObjectId) -> LinkOrigin {
    if let Some(&(id, _)) = txn.state.rules.copy_effects().get(&source) {
        return LinkOrigin::Effect(id);
    }
    match txn.current(source) {
        Ok(o) if o.copy_ends.is_some() => LinkOrigin::TimedEntry,
        Ok(o) if txn.as_copy(o) => LinkOrigin::Entry,
        _ => LinkOrigin::Printed,
    }
}

fn reader(txn: &RulesTxn, source: ObjectId, entry: Option<&StackInstance>) -> LinkOrigin {
    entry
        .filter(|entry| entry.source == Some(source))
        .map_or_else(|| origin(txn, source), |entry| entry.link_origin)
}

fn link_source_on_battlefield(txn: &RulesTxn, source: ObjectId) -> bool {
    txn.state
        .rules
        .objects
        .get(&source.card)
        .is_some_and(|o| o.id.incarnation == source.incarnation && o.zone == Zone::Battlefield)
}
fn linked_card_present(txn: &RulesTxn, exiled: ObjectId) -> bool {
    txn.current(exiled).is_ok_and(|o| {
        o.zone == Zone::Exile
            && txn.is_live(o.controller)
            && !txn
                .state
                .rules
                .tokens
                .get(&exiled.card)
                .is_some_and(|t| t.is_token(o))
    })
}
fn link_exiled_batch(txn: &mut RulesTxn, batch: &CommittedBatch, link: u32) -> Result<(), String> {
    let source = txn.entry(txn.kernel_root()?.stack_id)?.source_id()?;
    let exiles = (batch
        .occurrences
        .iter()
        .flat_map(|row| row.actual.movement.iter()))
    .any(|movement| movement.destination == Zone::Exile);
    let ends = |effect: &ResolvedEffect| {
        exiles
            && effect.duration.until == mtg_contracts::kir::Until::NextLinkedExile
            && effect.origin.source == Some(source)
    };
    if txn.state.rules.effects.iter().any(ends) {
        effects::damage::end_effects(txn.rules_mut(), ends);
    }
    for occurrence in &batch.occurrences {
        for movement in occurrence.actual.movement.iter() {
            if movement.destination == Zone::Exile {
                let moved = Some(occurrence.id.clone());
                txn.link_exile_return(source, link, movement.successor, moved, false);
            }
        }
    }
    Ok(())
}
fn link_exile_return(
    txn: &mut RulesTxn,
    source: ObjectId,
    link: u32,
    exiled: ObjectId,
    movement: Option<OccurrenceId>,
    until_leaves: bool,
) {
    if !txn.linked_card_present(exiled) {
        return;
    }
    let lenders = borrowed_group(running(txn), source);
    let link = LinkRow {
        link,
        source,
        kept: Kept::Exiled(exiled),
        movement,
        origin: reader(txn, source, running(txn)),
        lenders,
        until_leaves,
    };
    if !until_leaves || txn.link_source_on_battlefield(source) {
        let looker = linked_looker(txn, &link);
        txn.rules_mut().linked_exile.push(link);
        // CR 406.3: the source's controller as the card is exiled, though
        // control changed after the ability triggered.
        if let Some(player) = looker {
            allow_look(txn, exiled, player);
        }
    } else {
        // The target could itself be the source.
        txn.rules_mut().linked_returns.push(vec![link]);
    }
}
/// CR 406.3, 607.2a: the live controller of `source` on the battlefield,
/// when a [`Rule::LinkedExileLook`] of it lets them look at the cards
/// exiled face down with it.
fn linked_looker(txn: &RulesTxn, link: &LinkRow) -> Option<PlayerId> {
    let source = link.source;
    txn.current(link.exiled()?).ok()?.exiled_face_down?;
    let object = txn.current(source).ok()?;
    if !link.read_by(source, origin(txn, source), &[]) {
        return None;
    }
    (object.zone == Zone::Battlefield && txn.is_live(object.controller)).then_some(object)?;
    txn.static_rules(None, |r| matches!(r, Rule::LinkedExileLook))
        .ok()?
        .iter()
        .any(|held| held.maker.id() == Some(source))
        .then_some(object.controller)
}
/// CR 406.3: `player` may look at this card while it stays exiled face down.
pub(in crate::engine) fn allow_look(txn: &mut RulesTxn, exiled: ObjectId, player: PlayerId) {
    if txn.current(exiled).is_ok()
        && let Some(face_down) = txn
            .rules_mut()
            .objects
            .get_mut(&exiled.card)
            .and_then(|o| o.exiled_face_down.as_mut())
    {
        face_down.allow(player);
    }
}
/// CR 406.3: a player who gains control of a linked-look source may look at
/// its face-down linked cards from then on, and keeps that permission.
fn grant_linked_looks(txn: &mut RulesTxn) {
    let grants: Vec<_> = txn
        .state
        .rules
        .linked_exile
        .iter()
        .filter_map(|link| {
            let exiled = link.exiled()?;
            let face = txn.current(exiled).ok()?.exiled_face_down?;
            let player = linked_looker(txn, link)?;
            (!face.may_look(player)).then_some((exiled, player))
        })
        .collect();
    for (card, player) in grants {
        allow_look(txn, card, player);
    }
}
/// CR 607.2a, 400.7, 113.7a: only the linked abilities of the source's own
/// incarnation read its links: on the battlefield, or already on the stack
/// (resolving included) or triggered and waiting to be put there, or in a
/// lasting permission. A link
/// nothing can read again is dropped. Readers check the incarnation
/// themselves, so this is hygiene, never correctness.
fn linked_source_readable(txn: &RulesTxn, link: &LinkRow) -> bool {
    let source = link.source;
    let rules = &txn.state.rules;
    let names = |object: Option<ObjectId>| {
        object.is_some_and(|o| o.card == source.card && o.incarnation == source.incarnation)
    };
    // A covered copy may resume. Once its effect ends, only readers
    // that captured its identity still have access (CR 113.7a, 607.5).
    let present = txn.link_source_on_battlefield(source)
        && match link.origin {
            LinkOrigin::Effect(id) => rules.effects.iter().any(|effect| effect.id == id),
            LinkOrigin::TimedEntry => txn.current(source).is_ok_and(|o| o.copy_ends.is_some()),
            LinkOrigin::Printed | LinkOrigin::Entry | LinkOrigin::Borrowed { .. } => true,
        };
    present
        || rules
            .stack
            .iter()
            .chain(rules.detached.values())
            .any(|entry| names(entry.source) && entry.link_origin == link.origin)
        || rules.pending_triggers.iter().any(|t| names(t.source) && t.link_origin == link.origin)
        || rules
            .resolution_triggers
            .values()
            .flatten()
            .any(|watcher| names(watcher.source()))
        // CR 611.2a: a lasting permission outlives the object that gave it.
        || rules.effects.iter().any(|effect| {
            effect.kind.reads_linked_exile() && names(effect.origin.source)
        })
}
/// A link made while its source's ability resolved after the source left is
/// read by nothing once that entry leaves the stack.
fn prune_linked_reads(txn: &mut RulesTxn) {
    let rules = &txn.state.rules;
    let stale = |link: &LinkRow| !link.until_leaves && !linked_source_readable(txn, link);
    if rules.linked_exile.iter().any(stale) {
        let retained = rules
            .linked_exile
            .iter()
            .filter(|l| !stale(l))
            .cloned()
            .collect();
        txn.rules_mut().linked_exile = retained;
    }
}
fn collect_linked_returns(txn: &mut RulesTxn) {
    if txn.state.rules.linked_exile.is_empty() {
        return;
    }
    let mut retained = Vec::new();
    let mut returning = Vec::new();
    for link in &txn.state.rules.linked_exile {
        if link
            .exiled()
            .is_none_or(|exiled| txn.linked_card_present(exiled))
        {
            if !link.until_leaves {
                if linked_source_readable(txn, link) {
                    retained.push(link.clone());
                }
            } else if txn.link_source_on_battlefield(link.source) {
                retained.push(link.clone());
            } else {
                returning.push(link.clone());
            }
        }
    }
    if retained.len() != txn.state.rules.linked_exile.len() {
        txn.rules_mut().linked_exile = retained;
    }
    if !returning.is_empty() {
        txn.rules_mut().linked_returns.push(returning);
    }
}
impl RulesTxn {
    #[inline]
    pub(super) fn mana_sacrifice_released_links(
        &self,
        prior: &RulesTxn,
        member: ObjectId,
    ) -> Result<Vec<LinkRow>, String> {
        mana_sacrifice_released_links(self, prior, member)
    }

    #[inline]
    pub(super) fn valid_mana_sacrifice_links(
        &self,
        member: ObjectId,
        event: &EventId,
        links: &[LinkRow],
    ) -> bool {
        valid_mana_sacrifice_links(self, member, event, links)
    }
}

fn mana_sacrifice_released_links(
    txn: &RulesTxn,
    prior: &RulesTxn,
    member: ObjectId,
) -> Result<Vec<LinkRow>, String> {
    let released = prior
        .state
        .rules
        .linked_exile
        .iter()
        .filter(|link| link.belongs_to(member) && link.until_leaves)
        .filter(|link| !txn.state.rules.linked_exile.contains(link))
        .cloned()
        .collect::<Vec<_>>();
    if released.iter().any(|link| {
        !txn.state
            .rules
            .linked_returns
            .iter()
            .flatten()
            .any(|row| row == link)
    }) {
        return Err("sacrifice did not settle its linked return".into());
    }
    Ok(released)
}
fn valid_mana_sacrifice_links(
    txn: &RulesTxn,
    member: ObjectId,
    event: &EventId,
    links: &[LinkRow],
) -> bool {
    let pending = txn.state.rules.linked_returns.iter().flatten().chain(
        (txn.state.rules.all_frames())
            .filter_map(|frame| match frame {
                Frame::LinkedReturn { group } => Some(group.links.iter()),
                _ => None,
            })
            .flatten(),
    );
    let pending = pending
        .filter(|link| link.belongs_to(member) && link.until_leaves)
        .collect::<Vec<_>>();
    let mut exiled = BTreeSet::new();
    pending.iter().all(|link| links.contains(link))
        && links.iter().all(|link| {
            let Some(card) = link.exiled() else {
                return false;
            };
            link.belongs_to(member)
                && link.until_leaves
                && card != member
                && link.recorded(txn, event.occurrence.batch)
                && exiled.insert(card)
                && !txn.state.rules.linked_exile.contains(link)
                && (!txn.linked_card_present(card) || pending.contains(&link))
        })
}

/// The links that name `exiled`, which leaves exile to be cast.
pub(super) fn links_to(txn: &RulesTxn, exiled: ObjectId) -> Vec<LinkRow> {
    let links = txn.state.rules.linked_exile.iter();
    links
        .filter(|link| link.exiled() == Some(exiled))
        .cloned()
        .collect()
}

/// CR 734.1: the card these links name is back in exile. One whose source
/// left meanwhile returns it (CR 610.3) or is read by nothing.
pub(super) fn relink(txn: &mut RulesTxn, links: Vec<LinkRow>) {
    for link in links {
        let Some(exiled) = link.exiled() else {
            continue;
        };
        let looker = linked_looker(txn, &link);
        txn.rules_mut().linked_exile.push(link);
        // CR 406.3: the source may have changed control meanwhile.
        if let Some(player) = looker {
            allow_look(txn, exiled, player);
        }
    }
    txn.collect_linked_returns();
}

/// Whether [`links_to`] can have found `links` for `exiled`: a card has one.
pub(super) fn valid_links_to(txn: &RulesTxn, links: &[LinkRow], exiled: ObjectId) -> bool {
    links.len() <= 1
        && links
            .iter()
            .all(|link| link.exiled() == Some(exiled) && link.known(txn))
}

impl LinkRow {
    fn exiled(&self) -> Option<ObjectId> {
        match self.kept {
            Kept::Exiled(card) => Some(card),
            Kept::Player(_) => None,
        }
    }

    /// It names two of the game's cards and a move already made.
    fn known(&self, txn: &RulesTxn) -> bool {
        let cards = &txn.state.rules.cards;
        cards.contains_key(&self.source.card)
            && self
                .exiled()
                .is_some_and(|card| cards.contains_key(&card.card))
            && self.recorded(txn, txn.state.rules.next_batch_id)
    }

    /// CR 400.7: whether a move in a batch before `before` put the card in
    /// exile, or it was there with this source on the board the game started
    /// from. The source may be gone since.
    fn recorded(&self, txn: &RulesTxn, before: u64) -> bool {
        let Some(exiled) = self.exiled() else {
            return false;
        };
        match &self.movement {
            Some(movement) => exiled.incarnation > 0 && movement.batch < before,
            None => (txn.prepared.loaded_board())
                .is_some_and(|board| board.links(self.source, exiled, self.until_leaves)),
        }
    }

    fn belongs_to(&self, object: ObjectId) -> bool {
        self.source.card == object.card && self.source.incarnation == object.incarnation
    }

    /// CR 607.2a, 607.5, 400.7: a linked ability of this incarnation reads it.
    fn read_by(
        &self,
        source: ObjectId,
        group: LinkOrigin,
        lenders: &[ability_layers::GrantKey],
    ) -> bool {
        self.belongs_to(source) && lenders == self.lenders && group == self.origin
    }
}

impl RulesTxn {
    /// CR 607.2a, 607.3: the cards now in exile that the linked exile
    /// instruction of `source` put there. The incarnation is checked here
    /// (CR 400.7), so an object reads none of an earlier object's cards
    /// whether or not the store was pruned.
    #[inline]
    pub(in crate::engine) fn linked_cards(
        &self,
        source: ObjectId,
        entry: Option<&StackInstance>,
    ) -> Vec<ObjectId> {
        linked_cards(self, source, entry)
    }

    /// Whether `card` is one of [`Self::linked_cards`] of `source`.
    pub(in crate::engine) fn linked_to(&self, source: ObjectId, card: ObjectId) -> bool {
        linked_cards(self, source, None)
            .iter()
            .any(|exiled| exiled.card == card.card && exiled.incarnation == card.incarnation)
    }

    /// CR 607.2a, 610.3, 400.7: the permanent on the battlefield that exiled
    /// this card, if any, and whether the card returns when it leaves. Only
    /// [`Self::linked_cards`] says what a linked ability reads.
    #[inline]
    pub(in crate::engine) fn exile_link_source(
        &self,
        exiled: ObjectId,
    ) -> Option<(ObjectId, bool)> {
        exile_link_source(self, exiled)
    }
}

impl RulesTxn {}

fn linked_cards(txn: &RulesTxn, source: ObjectId, entry: Option<&StackInstance>) -> Vec<ObjectId> {
    // CR 113.7a, 607.5: a waiting ability reads as the object it is from did,
    // whatever its source has become a copy of since.
    let group = reader(txn, source, entry);
    let lenders = borrowed_group(entry, source);
    txn.state
        .rules
        .linked_exile
        .iter()
        .filter(|link| link.link == 0 && link.read_by(source, group, &lenders))
        .filter_map(LinkRow::exiled)
        .filter(|card| txn.linked_card_present(*card))
        .collect()
}
fn exile_link_source(txn: &RulesTxn, exiled: ObjectId) -> Option<(ObjectId, bool)> {
    txn.state
        .rules
        .linked_exile
        .iter()
        .find(|link| {
            link.exiled() == Some(exiled)
                && link_source_on_battlefield(txn, link.source)
                && txn.linked_card_present(exiled)
        })
        .map(|link| (link.source, link.until_leaves))
}

fn release_linked_exile(txn: &mut RulesTxn, source: ObjectId) {
    // CR 607.2a, 607.5: this leaves trigger reads only its own exile ability.
    let entry = running(txn);
    let group = reader(txn, source, entry);
    let lenders = borrowed_group(entry, source);
    let mut returning = Vec::new();
    txn.rules_mut().linked_exile.retain(|link| {
        if link.exiled().is_some() && link.link == 0 && link.read_by(source, group, &lenders) {
            returning.push(link.clone());
            false
        } else {
            true
        }
    });
    if !returning.is_empty() {
        txn.rules_mut().linked_returns.push(returning);
    }
}
fn schedule_linked_return(txn: &mut RulesTxn) {
    if txn.state.rules.linked_returns.is_empty()
        || matches!(txn.state.rules.frame, Frame::LinkedReturn { .. })
    {
        return;
    }
    if matches!(txn.state.rules.frame, Frame::Finished { .. } | Frame::Draw) {
        txn.rules_mut().linked_returns.clear();
        return;
    }
    let links = txn.rules_mut().linked_returns.remove(0);
    let resume = txn.save_frame(txn.working_frame());
    txn.rules_mut().frame = Frame::LinkedReturn {
        group: Box::new(PendingReturn {
            resume,
            links,
            hosts: vec![],
            paid: vec![],
            revealed: vec![],
        }),
    };
}
fn next_linked_entry_question(
    txn: &RulesTxn,
    group: &PendingReturn,
) -> Result<Option<(PlayerId, EntryQuestion)>, String> {
    let owner = |object: ObjectId| txn.state.rules.cards[&object.card].owner;
    // CR 101.4: each returning card's owner makes its choices, then
    // the authorized entries all occur together.
    for player in txn.apnap_players() {
        let found: Vec<_> = group
            .links
            .iter()
            .filter_map(LinkRow::exiled)
            .filter(|object| owner(*object) == player && txn.linked_card_present(*object))
            .collect();
        let hosts: Vec<_> = group
            .hosts
            .iter()
            .copied()
            .filter(|(object, _)| found.contains(object))
            .collect();
        let paid: Vec<_> = group
            .paid
            .iter()
            .copied()
            .filter(|(object, _)| found.contains(object))
            .collect();
        let revealed: Vec<_> = group
            .revealed
            .iter()
            .copied()
            .filter(|(object, _)| found.contains(object))
            .collect();
        if let Some(question) = txn.next_entry_question(
            player,
            &found,
            &hosts,
            &paid,
            &revealed,
            &kir::EntryTerms::default(),
        )? {
            return Ok(Some((player, question)));
        }
    }
    Ok(None)
}
fn linked_return_request(
    txn: &RulesTxn,
    group: &PendingReturn,
) -> Result<Option<Decision<Rules>>, String> {
    Ok(txn
        .next_linked_entry_question(group)?
        .map(|(player, question)| txn.entry_question_decision(player, question)))
}
fn linked_return_step(txn: &mut RulesTxn, mut group: PendingReturn) -> Result<(), String> {
    if let Some((player, question)) = txn.next_linked_entry_question(&group)? {
        let input = txn
            .rules_mut()
            .pending
            .take()
            .ok_or("missing linked entry choice")?;
        if input.player != player {
            return Err("linked entry choice belongs to another player".into());
        }
        RulesTxn::answer_entry_question(
            question,
            &input,
            &mut group.hosts,
            &mut group.paid,
            &mut group.revealed,
        )?;
        txn.rules_mut().frame = Frame::LinkedReturn {
            group: Box::new(group),
        };
        return Ok(());
    }
    let found: Vec<_> = group
        .links
        .iter()
        .filter_map(LinkRow::exiled)
        .filter(|object| txn.linked_card_present(*object))
        .collect();
    let terms = kir::EntryTerms::default();
    let entering = txn.search_entrants(&found, &group.hosts, &terms)?;
    if !entering.is_empty() {
        txn.commit_entry_group(
            BatchCause::LinkedReturn,
            None,
            &entering,
            &terms,
            &group.paid,
            &group.revealed,
            vec![],
        )?;
    }
    txn.rules_mut().frame = txn.saved_frame(group.resume)?.clone();
    Ok(())
}
fn validate_linked_returns(txn: &RulesTxn) -> Result<(), String> {
    let mut exiled = BTreeSet::new();
    let mut validate = |links: &[LinkRow], waiting: bool| -> Result<(), String> {
        if links.is_empty()
            || links.iter().any(|link| {
                let card = match link.kept {
                    Kept::Exiled(card) => card,
                    Kept::Player(player) => {
                        return waiting
                            || link.link != 1
                            || link.until_leaves
                            || link.movement.is_some()
                            || !txn.seating().has(player)
                            || !txn.state.rules.cards.contains_key(&link.source.card);
                    }
                };
                link.link != 0
                    || !exiled.insert(card)
                    || !link.known(txn)
                    || (link.until_leaves && txn.link_source_on_battlefield(link.source) == waiting)
                    || (!link.until_leaves
                        && waiting
                        && txn.link_source_on_battlefield(link.source))
                    || (!waiting && !txn.linked_card_present(card))
                    || (!waiting
                        && linked_looker(txn, link).is_some_and(|player| {
                            txn.current(card)
                                .ok()
                                .and_then(|o| o.exiled_face_down)
                                .is_some_and(|face_down| !face_down.may_look(player))
                        }))
            })
        {
            Err("linked exile incarnation invariant".into())
        } else {
            Ok(())
        }
    };
    if !txn.state.rules.linked_exile.is_empty() {
        validate(&txn.state.rules.linked_exile, false)?;
    }
    for links in &txn.state.rules.linked_returns {
        validate(links, true)?;
    }
    for frame in txn.state.rules.all_frames() {
        if let Frame::LinkedReturn { group } = frame {
            validate(&group.links, true)?;
            let found: BTreeSet<_> = group.links.iter().filter_map(LinkRow::exiled).collect();
            if group
                .hosts
                .iter()
                .map(|(object, _)| object)
                .chain(group.paid.iter().map(|(object, _)| object))
                .chain(group.revealed.iter().map(|(object, _)| object))
                .any(|object| !found.contains(object))
            {
                return Err("linked entry answer names a card outside the return".into());
            }
            txn.next_linked_entry_question(group)?;
        }
    }
    Ok(())
}
