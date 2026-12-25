//! CR 701.21a, 614.6, 734.1: a paid sacrifice keeps the actual move,
//! including any redirect that replaced the graveyard destination.
//! The engine's inverse supports graveyard and exile destinations.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use history_query::{HistoryAppearance, HistoryFact, HistoryId};
use linked_returns::LinkRow;
use stack_costs::ActivationUse;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChosenSacrifice {
    pub(in crate::engine) object: ObjectId,
    event: EventId,
    /// When the ability sacrifices its source, the receipt already has its row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    before: Option<Box<ObjectBefore>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    redirect: Option<ZoneRedirect>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    mana_uses: BTreeSet<ManaAbilityUse>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    activation_uses: BTreeSet<ActivationUse>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    released_links: Vec<LinkRow>,
    /// Replay compares the settled rules state after the exact inverse.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    other_departure_changes: bool,
}

impl ChosenSacrifice {
    pub(super) fn from_settlement(
        prior: &RulesTxn,
        txn: &RulesTxn,
        receipt: &ManaActivationReceipt,
        object: ObjectId,
        actuals: &[actuals::Actual],
    ) -> Result<Self, String> {
        let mut paid_rows = actuals.iter().filter_map(|row| {
            let Some(Facet::Moved {
                change,
                prior: Some(departing),
                ..
            }) = row.facet(FacetKind::Moved)
            else {
                return None;
            };
            (change.previous == object
                && row.facet(FacetKind::ZoneAction)
                    == Some(&Facet::ZoneAction(ZoneAction::Sacrifice {
                        player: receipt.player,
                    })))
            .then_some((&row.id, change, departing.as_ref()))
        });
        let (event, movement, departing) =
            paid_rows.next().ok_or("missing chosen sacrifice move")?;
        if paid_rows.next().is_some() {
            return Err("duplicate chosen sacrifice move".into());
        }
        let proof = Self {
            object,
            event: event.clone(),
            before: (object != receipt.source.object)
                .then(|| prior.object_before(object).map(Box::new))
                .transpose()?,
            redirect: movement.redirect.clone(),
            mana_uses: prior
                .state
                .rules
                .mana_ability_uses
                .iter()
                .filter(|key| key.source == object)
                .copied()
                .collect(),
            activation_uses: prior
                .state
                .rules
                .activation_uses
                .iter()
                .filter(|key| key.source == object)
                .copied()
                .collect(),
            released_links: txn.mana_sacrifice_released_links(prior, object)?,
            other_departure_changes: false,
        };
        let (proved_move, appearance) = proof.departure(receipt)?;
        let whole = MoveOutcome {
            components: vec![],
            ..movement.clone()
        };
        if proved_move != whole || *appearance != HistoryAppearance::from(departing) {
            return Err("chosen sacrifice evidence differs from its committed move".into());
        }
        proof.check_destination(txn, receipt, &proved_move, appearance)?;
        Ok(proof)
    }

    pub(super) fn before<'a>(&'a self, receipt: &'a ManaActivationReceipt) -> &'a ObjectBefore {
        self.before.as_deref().unwrap_or(&receipt.source)
    }

    /// CR 608.2h: the permanent as it last was, after any tap paid first.
    pub(super) fn given<'a>(
        &'a self,
        receipt: &'a ManaActivationReceipt,
    ) -> Result<described::Given<'a>, String> {
        let (_, appearance) = self.departure(receipt)?;
        Ok((self.before(receipt), &appearance.characteristics))
    }

    pub(super) fn keeps_departure(&self, receipt: &ManaActivationReceipt) -> bool {
        // CR 708.9 reveals a face-down object on departure. CR 610.3c
        // returns the linked card. CR 731.3a: a merged permanent's cards were
        // put in an order. An inverse cannot undo any of these changes.
        self.before(receipt).face_down.is_some()
            || !self.before(receipt).merged.is_empty()
            || !self.released_links.is_empty()
            || self.other_departure_changes
    }

    pub(super) fn keep_other_departure_changes(&mut self) {
        self.other_departure_changes = true;
    }

    pub(super) fn restore_departure(
        &self,
        txn: &mut RulesTxn,
        receipt: &ManaActivationReceipt,
    ) -> Result<(), String> {
        let before = self.before(receipt);
        if !txn.is_live(before.owner) {
            return Ok(());
        }
        let movement = self.movement(txn, receipt)?;
        if txn.current(movement.successor)?.zone != movement.destination {
            return Err("sacrificed mana member changed".into());
        }
        txn.remove_graveyard_member(movement.successor, movement.destination)?;
        let rules = txn.rules_mut();
        rules.commander_returns.remove(&movement.successor);
        rules
            .objects
            .insert(self.object.card, before.restored_object());
        rules
            .mana_ability_uses
            .extend(self.mana_uses.iter().copied());
        rules
            .activation_uses
            .extend(self.activation_uses.iter().copied());
        txn.reconcile_controllers()
    }

    pub(super) fn matches_ability(
        &self,
        txn: &RulesTxn,
        ability: &ManaAbility,
        receipt: &ManaActivationReceipt,
    ) -> bool {
        let Some(cost) = recorded_choice(ability).filter(|cost| cost.act == Act::Sacrifice) else {
            return false;
        };
        let facts = triggers::Frozen {
            mana_value: None,
            game: txn,
            facts: self.before(receipt),
            token: txn.is_token_card(self.before(receipt).components()),
            commander: None,
            live: true,
        };
        cost.count() == Some(1)
            && (!cost.excludes_source() || self.object != receipt.source.object)
            && crate::query::is_controlled_permanent(&facts, receipt.player)
            && (cost.filters()).any(|filter| {
                crate::query::matches_battlefield_pred(&facts, receipt.player, filter).is_yes()
            })
    }

    pub(super) fn check(
        &self,
        txn: &RulesTxn,
        receipt: &ManaActivationReceipt,
    ) -> Result<(), String> {
        let before = self.before(receipt);
        if self.before.is_some() == (self.object == receipt.source.object)
            || before.controller != receipt.player
        {
            return Err("invalid chosen sacrifice member facts".into());
        }
        query::validate_mana_member(txn, self.object, before)?;
        let own_tap = receipt.own_tap.as_ref();
        let [position, 0] = self.event.occurrence.path.as_slice() else {
            return Err("invalid chosen sacrifice cost position".into());
        };
        // The mana that was paid with it comes first.
        let mana = u32::from(!receipt.spent.is_empty());
        let ordered = match own_tap {
            None => *position == mana,
            Some(tap) if tap.member == 0 && tap.occurrence.batch == self.event.occurrence.batch => {
                let tap = tap.occurrence.path.as_slice();
                tap == [mana] && *position == mana + 1
                    || self.object != receipt.source.object
                        && tap == [mana + 1]
                        && *position == mana
            }
            _ => false,
        };
        if receipt.sacrificed
            || !receipt.written_taps.is_empty()
            || self.event.member != 0
            || !ordered
            || receipt.cost_events.len() != 1 + mana as usize + usize::from(own_tap.is_some())
            || !receipt.cost_events.contains(&self.event)
            || !txn.valid_mana_sacrifice_links(self.object, &self.event, &self.released_links)
        {
            return Err("invalid chosen sacrifice cost evidence".into());
        }
        self.check_uses(txn)?;
        self.movement(txn, receipt).map(|_| ())
    }

    pub(super) fn owns_departure(&self, event: &EventId) -> bool {
        self.event == *event
    }

    pub(super) fn movement(
        &self,
        txn: &RulesTxn,
        receipt: &ManaActivationReceipt,
    ) -> Result<MoveOutcome, String> {
        let (movement, appearance) = self.departure(receipt)?;
        self.check_destination(txn, receipt, &movement, appearance)?;
        Ok(movement)
    }

    fn departure<'a>(
        &self,
        receipt: &'a ManaActivationReceipt,
    ) -> Result<(MoveOutcome, &'a HistoryAppearance), String> {
        let before = self.before(receipt);
        let record = receipt
            .ledger
            .records
            .iter()
            .find(|record| {
                record.id == HistoryId::Actual(self.event.clone())
                    && matches!(record.fact, HistoryFact::Moved { .. })
            })
            .ok_or("missing chosen sacrifice turn fact")?;
        let HistoryFact::Moved {
            from: Some(Zone::Battlefield),
            to: Some(destination),
            appearance,
            ..
        } = &record.fact
        else {
            return Err("invalid chosen sacrifice turn fact".into());
        };
        let mut expected = HistoryAppearance::from(before);
        // CR 601.2h: tapping first can change the member's layered facts.
        // Settlement checks the ledger against the actual departure, and
        // restore replays that same order from the accepted choices.
        if receipt
            .own_tap
            .as_ref()
            .is_some_and(|tap| tap < &self.event)
        {
            expected.characteristics = appearance.characteristics.clone();
        }
        if record.player != receipt.player || **appearance != expected {
            return Err("invalid chosen sacrifice appearance".into());
        }
        let movement = MoveOutcome {
            previous: self.object,
            successor: ObjectId {
                face: CardFace::Front,
                incarnation: self
                    .object
                    .incarnation
                    .checked_add(1)
                    .ok_or("incarnation overflow")?,
                ..self.object
            },
            from: Zone::Battlefield,
            destination: *destination,
            redirect: self.redirect.clone(),
            components: vec![],
        };
        Ok((movement, appearance))
    }

    fn check_destination(
        &self,
        txn: &RulesTxn,
        receipt: &ManaActivationReceipt,
        movement: &MoveOutcome,
        appearance: &HistoryAppearance,
    ) -> Result<(), String> {
        let mut departing = self.before(receipt).clone();
        departing.characteristics = appearance.characteristics.clone();
        if !replacement::paid_move_destination(
            txn,
            &departing,
            movement,
            Zone::Graveyard {
                owner: departing.owner,
            },
        )? {
            return Err("invalid chosen sacrifice destination".into());
        }
        Ok(())
    }

    fn check_uses(&self, txn: &RulesTxn) -> Result<(), String> {
        for key in &self.mana_uses {
            if key.source != self.object
                || (txn.mana_limit(key)).is_none_or(|limit| key.nth >= limit.uses())
            {
                return Err("invalid retired mana ability use".into());
            }
        }
        for key in &self.activation_uses {
            if key.source != self.object
                || stack_costs::activation_limit(txn, key.key, key.ability)?
                    .is_none_or(|limit| key.nth >= limit.uses())
                || key.nth > 0
                    && !self.activation_uses.contains(&ActivationUse {
                        nth: key.nth - 1,
                        ..*key
                    })
            {
                return Err("invalid retired activation use".into());
            }
        }
        Ok(())
    }
}
