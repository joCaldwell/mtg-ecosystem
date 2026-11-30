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
    pub(in crate::engine) fn link_source_on_battlefield(&self, source: ObjectId) -> bool {
        self.state
            .rules
            .objects
            .get(&source.card)
            .is_some_and(|o| o.id.incarnation == source.incarnation && o.zone == Zone::Battlefield)
    }

    fn linked_card_present(&self, exiled: ObjectId) -> bool {
        self.current(exiled).is_ok_and(|o| {
            o.zone == Zone::Exile
                && self.is_live(o.controller)
                && o.hideaway.is_none()
                && !self
                    .state
                    .rules
                    .tokens
                    .get(&exiled.card)
                    .is_some_and(|t| t.is_token(o))
        })
    }

    pub(in crate::engine) fn link_exile_return(
        &mut self,
        source: ObjectId,
        exiled: ObjectId,
        movement: OccurrenceId,
        waits_for_trigger: bool,
    ) {
        if !self.linked_card_present(exiled) {
            return;
        }
        let link = ExileLink {
            source,
            exiled,
            movement,
            waits_for_trigger,
        };
        if waits_for_trigger || self.link_source_on_battlefield(source) {
            self.rules_mut().linked_exile.push(link);
        } else {
            // The target could itself be the source.
            self.rules_mut().linked_returns.push(vec![link]);
        }
    }

    pub(super) fn collect_linked_returns(&mut self) {
        if self.state.rules.linked_exile.is_empty() {
            return;
        }
        let mut retained = Vec::new();
        let mut returning = Vec::new();
        for link in &self.state.rules.linked_exile {
            if self.linked_card_present(link.exiled) {
                if link.waits_for_trigger || self.link_source_on_battlefield(link.source) {
                    retained.push(link.clone());
                } else {
                    returning.push(link.clone());
                }
            }
        }
        if retained.len() != self.state.rules.linked_exile.len() {
            self.rules_mut().linked_exile = retained;
        }
        if !returning.is_empty() {
            self.rules_mut().linked_returns.push(returning);
        }
    }

    pub(super) fn release_linked_exile(&mut self, source: ObjectId) {
        let mut returning = Vec::new();
        self.rules_mut().linked_exile.retain(|link| {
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
            self.rules_mut().linked_returns.push(returning);
        }
    }

    /// No priority, state-based actions, or trigger placement between the
    /// departure and the return's entry procedure.
    pub(super) fn schedule_linked_return(&mut self) {
        if self.state.rules.linked_returns.is_empty()
            || matches!(self.state.rules.frame, Frame::LinkedReturn { .. })
        {
            return;
        }
        if matches!(self.state.rules.frame, Frame::Finished { .. } | Frame::Draw) {
            self.rules_mut().linked_returns.clear();
            return;
        }
        let links = self.rules_mut().linked_returns.remove(0);
        let resume = self.save_frame(self.working_frame());
        self.rules_mut().frame = Frame::LinkedReturn {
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
        &self,
        group: &PendingReturn,
    ) -> Result<Option<(PlayerId, EntryQuestion)>, String> {
        let owner = |object: ObjectId| self.state.rules.cards[&object.card].owner;
        // CR 101.4: each returning card's owner makes its choices, then
        // the authorized entries all occur together.
        for player in self.apnap_players() {
            let found: Vec<_> = group
                .links
                .iter()
                .map(|link| link.exiled)
                .filter(|object| owner(*object) == player && self.linked_card_present(*object))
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
                self.next_entry_question(player, &found, &hosts, &paid, &revealed)?
            {
                return Ok(Some((player, question)));
            }
        }
        Ok(None)
    }

    pub(in crate::engine) fn linked_return_request(
        &self,
        group: &PendingReturn,
    ) -> Result<Option<Decision<Rules>>, String> {
        Ok(self
            .next_linked_entry_question(group)?
            .map(|(player, question)| self.entry_question_decision(player, question)))
    }

    pub(super) fn linked_return_step(&mut self, mut group: PendingReturn) -> Result<(), String> {
        if let Some((player, question)) = self.next_linked_entry_question(&group)? {
            let input = self
                .rules_mut()
                .pending
                .take()
                .ok_or("missing linked entry choice")?;
            if input.player != player {
                return Err("linked entry choice belongs to another player".into());
            }
            Self::answer_entry_question(
                question,
                &input,
                &mut group.hosts,
                &mut group.paid,
                &mut group.revealed,
            )?;
            self.rules_mut().frame = Frame::LinkedReturn {
                group: Box::new(group),
            };
            return Ok(());
        }
        let found: Vec<_> = group
            .links
            .iter()
            .map(|link| link.exiled)
            .filter(|object| self.linked_card_present(*object))
            .collect();
        let entering = self.search_entrants(&found, &group.hosts)?;
        if !entering.is_empty() {
            self.commit_entry_group(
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
        self.rules_mut().frame = self.saved_frame(group.resume)?.clone();
        Ok(())
    }

    pub(super) fn validate_linked_returns(&self) -> Result<(), String> {
        let mut exiled = BTreeSet::new();
        let mut validate = |links: &[ExileLink], waiting: bool| -> Result<(), String> {
            if links.is_empty()
                || links.iter().any(|link| {
                    !exiled.insert(link.exiled)
                        || !self.state.rules.cards.contains_key(&link.source.card)
                        || !self.state.rules.cards.contains_key(&link.exiled.card)
                        || link.exiled.incarnation == 0
                        || link.movement.batch >= self.state.rules.next_batch_id
                        || (!link.waits_for_trigger
                            && self.link_source_on_battlefield(link.source) == waiting)
                        || (link.waits_for_trigger
                            && waiting
                            && self.link_source_on_battlefield(link.source))
                        || (!waiting && !self.linked_card_present(link.exiled))
                })
            {
                Err("linked exile incarnation invariant".into())
            } else {
                Ok(())
            }
        };
        if !self.state.rules.linked_exile.is_empty() {
            validate(&self.state.rules.linked_exile, false)?;
        }
        for links in &self.state.rules.linked_returns {
            validate(links, true)?;
        }
        for frame in self
            .state
            .rules
            .frames
            .iter()
            .chain(std::iter::once(&self.state.rules.frame))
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
                self.next_linked_entry_question(group)?;
            }
        }
        Ok(())
    }
}
