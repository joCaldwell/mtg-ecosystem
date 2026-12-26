//! CR 400.7 and 610.3b–d: the source's departure returns only the objects
//! actually exiled, as one event for every simultaneous set of departures.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use kir::{EntryQuestion, EntryReveals};
use mtg_contracts::kir::{Rule, StaticEffect};

use mtg_contracts::kir::{Ends, LinkKind};

/// CR 400.7. Turning a permanent over changes its face, not its incarnation.
fn same(a: ObjectId, b: ObjectId) -> bool {
    a.card == b.card && a.incarnation == b.incarnation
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
#[serde(tag = "row", rename_all = "snake_case", deny_unknown_fields)]
pub enum LinkRow {
    Player {
        group: LinkGroup,
        player: PlayerId,
    },
    Exile {
        group: LinkGroup,
        card: ObjectId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        movement: Option<OccurrenceId>,
        until_leaves: bool,
    },
    On {
        kind: LinkKind,
        card: ObjectId,
        host: ObjectId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        movement: Option<OccurrenceId>,
    },
    Pair {
        a: ObjectId,
        b: ObjectId,
        controller: PlayerId,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LinkGroup {
    pub(super) source: ObjectId,
    link: u32,
    origin: LinkOrigin,
    lenders: Vec<ability_layers::GrantKey>,
}

impl LinkRow {
    fn group(&self) -> Option<&LinkGroup> {
        match self {
            Self::Player { group, .. } | Self::Exile { group, .. } => Some(group),
            _ => None,
        }
    }
    pub(super) fn lenders(&self) -> &[ability_layers::GrantKey] {
        self.group().map_or(&[], |g| &g.lenders)
    }
    fn returns(&self) -> bool {
        matches!(
            self,
            Self::Exile {
                until_leaves: true,
                ..
            }
        )
    }
    fn made_by(&self, object: ObjectId) -> bool {
        self.group().is_some_and(|g| same(g.source, object))
    }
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
        let row = LinkRow::Player {
            player,
            group: LinkGroup {
                source,
                link,
                origin: reader(self, source, running(self)),
                lenders: borrowed_group(running(self), source),
            },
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
                let LinkRow::Player { player, group: by } = row else {
                    return None;
                };
                (by.link == link && row.read_by(source, group, &lenders) && self.is_live(*player))
                    .then_some(*player)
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
    pub(in crate::engine) fn linked_object(&self, id: ObjectId, zone: Zone) -> Option<&Object> {
        self.state
            .rules
            .objects
            .get(&id.card)
            .filter(|o| o.zone == zone && same(o.id, id))
    }
    pub(in crate::engine) fn linked_permanent(&self, id: ObjectId) -> Option<&Object> {
        self.linked_object(id, Zone::Battlefield)
    }

    pub(in crate::engine) fn partner(&self, id: ObjectId) -> Option<ObjectId> {
        self.state
            .rules
            .linked_exile
            .iter()
            .find_map(|link| match *link {
                LinkRow::Pair { a, b, .. } if same(a, id) => Some(b),
                LinkRow::Pair { a, b, .. } if same(b, id) => Some(a),
                _ => None,
            })
    }

    fn pair_live(&self, a: ObjectId, b: ObjectId, controller: PlayerId) -> Result<bool, String> {
        if same(a, b) || !self.is_live(controller) {
            return Ok(false);
        }
        for id in [a, b] {
            let Some(object) = self.linked_permanent(id) else {
                return Ok(false);
            };
            if !object.present_on_battlefield()
                || object.controller != controller
                || !self
                    .type_layer(object.id)?
                    .facts
                    .has_type(CardKind::Creature)
            {
                return Ok(false);
            }
        }
        Ok(true)
    }

    pub(in crate::engine) fn pair(
        &mut self,
        a: ObjectId,
        b: ObjectId,
        controller: PlayerId,
    ) -> Result<bool, String> {
        if self.partner(a).is_some()
            || self.partner(b).is_some()
            || !self.pair_live(a, b, controller)?
        {
            return Ok(false);
        }
        self.rules_mut()
            .linked_exile
            .push(LinkRow::Pair { a, b, controller });
        Ok(true)
    }

    /// CR 702.99b-c. Install only a real face-up exile arrival, never a token.
    pub(in crate::engine) fn join_exile(
        &mut self,
        kind: LinkKind,
        card: ObjectId,
        host: ObjectId,
        movement: Option<OccurrenceId>,
    ) -> bool {
        if kind != LinkKind::Encoded
            || self.linked_permanent(host).is_none()
            || self
                .linked_object(card, Zone::Exile)
                .is_none_or(|o| o.exiled_face_down.is_some())
            || self.state.rules.tokens.contains_key(&card.card)
            || self
                .state
                .rules
                .linked_exile
                .iter()
                .any(|row| row.card() == Some(card))
        {
            return false;
        }
        self.rules_mut().linked_exile.push(LinkRow::On {
            kind,
            card,
            host,
            movement,
        });
        true
    }

    /// CR 702.95e, 702.26f. A subsequent return of control cannot restore a pair.
    pub(super) fn settle_relations(&mut self) -> Result<(), String> {
        for index in (0..self.state.rules.linked_exile.len()).rev() {
            let expires = match self.state.rules.linked_exile[index] {
                LinkRow::Pair { a, b, controller } => !self.pair_live(a, b, controller)?,
                LinkRow::On { card, host, .. } => {
                    self.linked_permanent(host).is_none()
                        || self.linked_object(card, Zone::Exile).is_none()
                }
                _ => false,
            };
            if expires {
                self.rules_mut().linked_exile.remove(index);
            }
        }
        Ok(())
    }

    pub(super) fn related_link(
        &self,
        id: ObjectId,
        kind: LinkKind,
        ends: Ends,
        source: ObjectId,
    ) -> bool {
        match kind {
            LinkKind::Paired => self
                .partner(source)
                .is_some_and(|other| same(other, id) || ends == Ends::Both && same(id, source)),
            LinkKind::Encoded => ends==Ends::Other && self.state.rules.linked_exile.iter().any(|row|matches!(row,
                LinkRow::On{kind:held,host,card,..} if *held==kind && same(*host,id) && same(*card,source))),
            LinkKind::Exiled => ends == Ends::Other && self.linked_to(source, id),
        }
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
    links.filter_map(|link| Some((link.group()?.source, link.exiled()?, link.returns())))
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
    let link = LinkRow::Exile {
        group: LinkGroup {
            link,
            source,
            origin: reader(txn, source, running(txn)),
            lenders,
        },
        card: exiled,
        movement,
        until_leaves,
    };
    if !until_leaves || txn.linked_permanent(source).is_some() {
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
    let source = txn.linked_permanent(link.group()?.source)?.id;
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
    let Some(link) = link.group() else {
        return true;
    };
    let source = link.source;
    let rules = &txn.state.rules;
    let names = |object: Option<ObjectId>| object.is_some_and(|o| same(o, source));
    // A covered copy may resume. Once its effect ends, only readers
    // that captured its identity still have access (CR 113.7a, 607.5).
    let present = txn.linked_permanent(source).is_some()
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
    let stale = |link: &LinkRow| !link.returns() && !linked_source_readable(txn, link);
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
            if !link.returns() {
                if linked_source_readable(txn, link) {
                    retained.push(link.clone());
                }
            } else if link
                .group()
                .is_some_and(|g| txn.linked_permanent(g.source).is_some())
            {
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
        .filter(|link| link.made_by(member) && link.returns())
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
        .filter(|link| link.made_by(member) && link.returns())
        .collect::<Vec<_>>();
    let mut exiled = BTreeSet::new();
    pending.iter().all(|link| links.contains(link))
        && links.iter().all(|link| {
            let Some(card) = link.exiled() else {
                return false;
            };
            link.made_by(member)
                && link.returns()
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
        .filter(|link| link.card() == Some(exiled))
        .cloned()
        .collect()
}

/// CR 734.1: the card these links name is back in exile. One whose source
/// left meanwhile returns it (CR 610.3) or is read by nothing.
pub(super) fn relink(txn: &mut RulesTxn, links: Vec<LinkRow>) {
    for link in links {
        let Some(exiled) = link.exiled() else {
            if let LinkRow::On {
                kind,
                card,
                host,
                movement,
            } = link
            {
                txn.join_exile(kind, card, host, movement);
            }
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
            .all(|link| link.card() == Some(exiled) && link.known(txn))
}

impl LinkRow {
    fn card(&self) -> Option<ObjectId> {
        match self {
            Self::On { card, .. } => Some(*card),
            _ => self.exiled(),
        }
    }
    fn exiled(&self) -> Option<ObjectId> {
        if let Self::Exile { card, .. } = self {
            Some(*card)
        } else {
            None
        }
    }

    /// It names two of the game's cards and a move already made.
    fn known(&self, txn: &RulesTxn) -> bool {
        if let Self::On {
            kind,
            host,
            card,
            movement,
        } = self
        {
            return *kind != LinkKind::Paired
                && host.card != card.card
                && txn.state.rules.cards.contains_key(&host.card)
                && txn.state.rules.cards.contains_key(&card.card)
                && match movement {
                    Some(id) => card.incarnation > 0 && id.batch < txn.state.rules.next_batch_id,
                    None => txn
                        .prepared
                        .loaded_board()
                        .is_some_and(|b| b.on(*host, *card, *kind)),
                };
        }
        let cards = &txn.state.rules.cards;
        self.group()
            .is_some_and(|g| cards.contains_key(&g.source.card))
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
        let Self::Exile {
            movement, group, ..
        } = self
        else {
            return false;
        };
        match movement {
            Some(movement) => exiled.incarnation > 0 && movement.batch < before,
            None => txn
                .prepared
                .loaded_board()
                .is_some_and(|board| board.links(group.source, exiled, self.returns())),
        }
    }

    /// CR 607.2a, 607.5, 400.7: a linked ability of this incarnation reads it.
    fn read_by(
        &self,
        source: ObjectId,
        group: LinkOrigin,
        lenders: &[ability_layers::GrantKey],
    ) -> bool {
        self.group()
            .is_some_and(|g| same(g.source, source) && lenders == g.lenders && group == g.origin)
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
}

fn linked_cards(txn: &RulesTxn, source: ObjectId, entry: Option<&StackInstance>) -> Vec<ObjectId> {
    // CR 113.7a, 607.5: a waiting ability reads as the object it is from did,
    // whatever its source has become a copy of since.
    let group = reader(txn, source, entry);
    let lenders = borrowed_group(entry, source);
    txn.state
        .rules
        .linked_exile
        .iter()
        .filter(|link| {
            link.group().is_some_and(|g| g.link == 0) && link.read_by(source, group, &lenders)
        })
        .filter_map(LinkRow::exiled)
        .filter(|card| txn.linked_card_present(*card))
        .collect()
}
fn release_linked_exile(txn: &mut RulesTxn, source: ObjectId) {
    // CR 607.2a, 607.5: this leaves trigger reads only its own exile ability.
    let entry = running(txn);
    let group = reader(txn, source, entry);
    let lenders = borrowed_group(entry, source);
    let mut returning = Vec::new();
    txn.rules_mut().linked_exile.retain(|link| {
        if link.exiled().is_some()
            && link.group().is_some_and(|g| g.link == 0)
            && link.read_by(source, group, &lenders)
        {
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
    let mut paired = BTreeSet::new();
    let mut exiled = BTreeSet::new();
    let mut validate = |links: &[LinkRow], waiting: bool| -> Result<(), String> {
        if links.is_empty()
            || links.iter().any(|link| {
                let (card, group) = match link {
                    LinkRow::On { card, host, .. } => {
                        return waiting
                            || !exiled.insert(*card)
                            || !link.known(txn)
                            || txn.linked_permanent(*host).is_none()
                            || !txn.linked_card_present(*card)
                            || txn
                                .current(*card)
                                .is_ok_and(|o| o.exiled_face_down.is_some());
                    }
                    LinkRow::Pair { a, b, controller } => {
                        return waiting
                            || !paired.insert(a.card)
                            || !paired.insert(b.card)
                            || !txn.pair_live(*a, *b, *controller).unwrap_or(false);
                    }
                    LinkRow::Player { group, player } => {
                        return waiting
                            || group.link != 1
                            || !txn.seating().has(*player)
                            || !txn.state.rules.cards.contains_key(&group.source.card);
                    }
                    LinkRow::Exile { card, group, .. } => (*card, group),
                };
                group.link != 0
                    || !exiled.insert(card)
                    || !link.known(txn)
                    || (link.returns()
                        && link
                            .group()
                            .is_some_and(|g| txn.linked_permanent(g.source).is_some())
                            == waiting)
                    || (!link.returns()
                        && waiting
                        && link
                            .group()
                            .is_some_and(|g| txn.linked_permanent(g.source).is_some()))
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
