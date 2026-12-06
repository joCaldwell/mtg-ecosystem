//! CR 400.7 and 610.3b–d: the source's departure returns only the objects
//! actually exiled, as one event for every simultaneous set of departures.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use kir::{EntryQuestion, EntryReveals};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExileLink {
    source: ObjectId,
    exiled: ObjectId,
    movement: OccurrenceId,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    waits_for_trigger: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PendingReturn {
    pub(super) resume: FrameLink,
    links: Vec<ExileLink>,
    hosts: Vec<(ObjectId, AttachmentHost)>,
    paid: Vec<(ObjectId, bool)>,
    revealed: EntryReveals,
}

impl RulesTxn {
    /// A face change or phasing does not make the source leave (CR 701.28c,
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
    pub(in crate::engine) fn link_exile_return(
        &mut self,
        source: ObjectId,
        exiled: ObjectId,
        movement: OccurrenceId,
        waits_for_trigger: bool,
    ) {
        link_exile_return(self, source, exiled, movement, waits_for_trigger)
    }

    #[inline]
    pub(super) fn collect_linked_returns(&mut self) {
        collect_linked_returns(self)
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
            && o.hideaway.is_none()
            && !txn
                .state
                .rules
                .tokens
                .get(&exiled.card)
                .is_some_and(|t| t.is_token(o))
    })
}
fn link_exile_return(
    txn: &mut RulesTxn,
    source: ObjectId,
    exiled: ObjectId,
    movement: OccurrenceId,
    waits_for_trigger: bool,
) {
    if !txn.linked_card_present(exiled) {
        return;
    }
    let link = ExileLink {
        source,
        exiled,
        movement,
        waits_for_trigger,
    };
    if waits_for_trigger || txn.link_source_on_battlefield(source) {
        txn.rules_mut().linked_exile.push(link);
    } else {
        // The target could itself be the source.
        txn.rules_mut().linked_returns.push(vec![link]);
    }
}
fn collect_linked_returns(txn: &mut RulesTxn) {
    if txn.state.rules.linked_exile.is_empty() {
        return;
    }
    let mut retained = Vec::new();
    let mut returning = Vec::new();
    for link in &txn.state.rules.linked_exile {
        if txn.linked_card_present(link.exiled) {
            if link.waits_for_trigger || txn.link_source_on_battlefield(link.source) {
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
    ) -> Result<Vec<ExileLink>, String> {
        mana_sacrifice_released_links(self, prior, member)
    }

    #[inline]
    pub(super) fn valid_mana_sacrifice_links(
        &self,
        member: ObjectId,
        event: &EventId,
        links: &[ExileLink],
    ) -> bool {
        valid_mana_sacrifice_links(self, member, event, links)
    }
}

fn mana_sacrifice_released_links(
    txn: &RulesTxn,
    prior: &RulesTxn,
    member: ObjectId,
) -> Result<Vec<ExileLink>, String> {
    let released = prior
        .state
        .rules
        .linked_exile
        .iter()
        .filter(|link| link.belongs_to(member) && !link.waits_for_trigger)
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
    links: &[ExileLink],
) -> bool {
    let pending = txn.state.rules.linked_returns.iter().flatten().chain(
        std::iter::once(&txn.state.rules.frame)
            .chain(txn.state.rules.frames.iter())
            .filter_map(|frame| match frame {
                Frame::LinkedReturn { group } => Some(group.links.iter()),
                _ => None,
            })
            .flatten(),
    );
    let pending = pending
        .filter(|link| link.belongs_to(member) && !link.waits_for_trigger)
        .collect::<Vec<_>>();
    let mut exiled = BTreeSet::new();
    pending.iter().all(|link| links.contains(link))
        && links.iter().all(|link| {
            link.belongs_to(member)
                && !link.waits_for_trigger
                && link.exiled.incarnation > 0
                && link.exiled != member
                && link.movement.batch < event.occurrence.batch
                && exiled.insert(link.exiled)
                && !txn.state.rules.linked_exile.contains(link)
                && (!txn.linked_card_present(link.exiled) || pending.contains(&link))
        })
}

impl ExileLink {
    fn belongs_to(&self, object: ObjectId) -> bool {
        self.source.card == object.card && self.source.incarnation == object.incarnation
    }
}

fn release_linked_exile(txn: &mut RulesTxn, source: ObjectId) {
    let mut returning = Vec::new();
    txn.rules_mut().linked_exile.retain(|link| {
        if link.waits_for_trigger
            && link.source.card == source.card
            && link.source.incarnation == source.incarnation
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
            .map(|link| link.exiled)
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
        if let Some(question) =
            txn.next_entry_question(player, &found, &hosts, &paid, &revealed, None)?
        {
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
        .map(|link| link.exiled)
        .filter(|object| txn.linked_card_present(*object))
        .collect();
    let entering = txn.search_entrants(&found, &group.hosts, None)?;
    if !entering.is_empty() {
        txn.commit_entry_group(
            BatchCause::LinkedReturn,
            None,
            &entering,
            false,
            None,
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
    let mut validate = |links: &[ExileLink], waiting: bool| -> Result<(), String> {
        if links.is_empty()
            || links.iter().any(|link| {
                !exiled.insert(link.exiled)
                    || !txn.state.rules.cards.contains_key(&link.source.card)
                    || !txn.state.rules.cards.contains_key(&link.exiled.card)
                    || link.exiled.incarnation == 0
                    || link.movement.batch >= txn.state.rules.next_batch_id
                    || (!link.waits_for_trigger
                        && txn.link_source_on_battlefield(link.source) == waiting)
                    || (link.waits_for_trigger
                        && waiting
                        && txn.link_source_on_battlefield(link.source))
                    || (!waiting && !txn.linked_card_present(link.exiled))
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
    for frame in txn
        .state
        .rules
        .frames
        .iter()
        .chain(std::iter::once(&txn.state.rules.frame))
    {
        if let Frame::LinkedReturn { group } = frame {
            validate(&group.links, true)?;
            let found: BTreeSet<_> = group.links.iter().map(|link| link.exiled).collect();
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
