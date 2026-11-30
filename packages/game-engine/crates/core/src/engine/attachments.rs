//! Finite attachments; pinned CR 301.5, 303.4, 701.3, 702.6/11/18,
//! 611.3a, 613.1f/4c, 704.5m/n and 603.10a.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
// One equip can begin an otherwise empty-stack episode. Four Rancors can
// each enter the graveyard once per episode; recasting requires an empty stack.

impl RulesTxn {
    /// Only the inner permanent-completion movement changes; the caller still
    /// owns stack removal, completion history, priority and stabilization.
    pub(super) fn finish_spell_aura_entry(
        &mut self,
        source: ObjectId,
        controller: PlayerId,
        target: AttachmentHost,
        stack_id: StackId,
    ) -> Result<(), String> {
        if self.current(source)?.controller != controller {
            return Err("Aura completion controller mismatch".into());
        }
        self.commit_entry_batch(
            BatchCause::SpellCompletion {
                stack_id,
                player: controller,
                source,
            },
            EventGroup::Occurrence {
                proposed: ProposedEvent::Move {
                    object: source,
                    destination: Zone::Battlefield,
                },
            },
            &[(
                source,
                events::EntryOverride {
                    attached_to: Some(target),
                    ..Default::default()
                },
            )],
        )?;
        Ok(())
    }

    /// CR 303.4f–i, 608.3c: either a choice made on entry or the legal
    /// target of a resolving Aura spell establishes its attachment.
    pub(super) fn validate_aura_entry(
        &self,
        object: ObjectId,
        target: AttachmentHost,
    ) -> Result<(), String> {
        let source = self.current(object)?;
        let characteristics = self.structural_characteristics(object)?;
        let owner = self.state.rules.cards[&object.card].owner;
        let chosen = source.zone == Zone::Exile
            || matches!(source.zone, Zone::Library { owner: p } | Zone::Graveyard { owner: p } | Zone::Hand { owner: p } if p == owner);
        if !(source.zone == Zone::Stack || chosen)
            || !characteristics.has_supported_aura_subtypes()
            || !self.is_live(source.controller)
            || !match target {
                AttachmentHost::Object(target) => {
                    self.attachment_target_type_valid(object, target)?
                        && self
                            .current(target)
                            .is_ok_and(|o| o.present_on_battlefield() && self.is_live(o.controller))
                        && (chosen || self.targetable_by(target, source.controller)?)
                        && !self.protected_from(target, &characteristics)?
                }
                AttachmentHost::Player { player } => {
                    self.aura_enchants_player(object)? && self.is_live(player)
                }
            }
        {
            return Err("invalid attached Aura entry".into());
        }
        Ok(())
    }

    pub(super) fn aura_enchants_player(&self, aura: ObjectId) -> Result<bool, String> {
        let definition = self.copiable_definition(aura)?;
        Ok(definition.characteristics.has_supported_aura_subtypes()
            && definition
                .spell
                .as_ref()
                .and_then(|spell| spell.targets.first())
                .is_some_and(|spec| spec.domain == TargetDomain::AnyPlayer))
    }

    /// CR 301.5/303.4/701.3: type/domain validity only. Exact incarnation,
    /// battlefield presence and spell targetability belong to the caller. In
    /// particular, gaining Hexproof/Shroud never ends an existing attachment.
    pub(crate) fn attachment_target_type_valid(
        &self,
        source: ObjectId,
        target: ObjectId,
    ) -> Result<bool, String> {
        let definition = self.copiable_definition(source)?;
        let target_characteristics = self.structural_characteristics(target)?;
        if definition.characteristics.subtypes == ["Equipment"] {
            return Ok(!self
                .structural_characteristics(source)?
                .has_type(CardKind::Creature)
                && target_characteristics.has_type(CardKind::Creature));
        }
        if definition.characteristics.has_supported_aura_subtypes() {
            return Ok(definition
                .spell
                .as_ref()
                .and_then(|p| p.targets.first())
                .is_some_and(|spec| match spec.domain {
                    TargetDomain::BattlefieldCreature => {
                        target_characteristics.has_type(CardKind::Creature)
                    }
                    TargetDomain::BattlefieldPermanent => {
                        spec.filter.as_ref().is_some_and(|filter| {
                            filter.types.is_empty()
                                || filter
                                    .types
                                    .iter()
                                    .any(|kind| target_characteristics.has_type(*kind))
                        })
                    }
                    _ => false,
                }));
        }
        Ok(false)
    }

    pub(crate) fn validate_attachment_state(&self) -> Result<(), String> {
        let timestamps = self.state.rules.timestamps;
        if timestamps.next() == 0 {
            return Err("snapshot timestamp counter invariant".into());
        }
        for o in self.state.rules.objects.values() {
            // CR 613.7m: an APNAP position among the game's seats.
            if usize::from(o.keyword_rank) >= self.state.rules.players.len() {
                return Err("snapshot timestamp rank invariant".into());
            }
            if o.keyword_timestamp.is_some() != (o.zone == Zone::Battlefield)
                || o.keyword_timestamp.is_some_and(|t| !timestamps.contains(t))
                || o.battlefield_entry_timestamp.is_some() != o.battlefield_entry_turn.is_some()
                || o.battlefield_entry_timestamp
                    .is_some_and(|t| !timestamps.contains(t) || Some(t) > o.keyword_timestamp)
            {
                return Err("snapshot battlefield timestamp invariant".into());
            }
            if o.attached_to.is_some() != o.attachment_timestamp.is_some()
                || o.attachment_timestamp
                    .is_some_and(|t| !timestamps.contains(t) || Some(t) > o.keyword_timestamp)
            {
                return Err("snapshot attachment timestamp invariant".into());
            }
            let Some(target) = o.attached_to else {
                continue;
            };
            if let AttachmentHost::Player { player } = target {
                if o.zone != Zone::Battlefield
                    || !self.is_live(o.controller)
                    || !self.state.rules.original_seating.contains(&player)
                    || !self.aura_enchants_player(o.id)?
                {
                    return Err("snapshot player attachment invariant".into());
                }
                continue;
            }
            let target = target.object().ok_or("missing attachment object")?;
            // A departed/moved target can remain recorded until CR 704.5m/n.
            // Never follow its successor or accept an invented future target.
            let known_target = self.state.rules.objects.get(&target.card).map_or_else(
                || {
                    self.state
                        .rules
                        .cards
                        .get(&target.card)
                        .is_some_and(|c| !self.is_live(c.owner))
                },
                |current| {
                    current.id.incarnation > target.incarnation
                        || (current.id == target && current.zone == Zone::Battlefield)
                },
            );
            // Only a printed Aura or Equipment attaches; one whose type a
            // layer-4 effect removed waits for CR 704.5p (checked below).
            if o.zone != Zone::Battlefield
                || !self.is_live(o.controller)
                || o.id == target
                || !self
                    .copiable_definition(o.id)?
                    .characteristics
                    .subtypes
                    .iter()
                    .any(|s| s == "Equipment" || s == "Aura")
                || !known_target
            {
                return Err("snapshot attachment invariant".into());
            }
        }
        // Illegal attachments may exist during resolution. A priority request
        // proves stabilization finished, so every applicable SBA was applied.
        if matches!(self.state.rules.frame, Frame::Priority) {
            let mut pending = Vec::new();
            self.attachment_sbas(&mut pending)?;
            if !pending.is_empty() {
                return Err("unstabilized attachment at priority".into());
            }
        }
        Ok(())
    }

    pub(crate) fn target_is_creature(&self, object: ObjectId) -> bool {
        self.current(object)
            .is_ok_and(|o| o.present_on_battlefield())
            && self
                .structural_characteristics(object)
                .is_ok_and(|d| d.has_type(CardKind::Creature))
    }
    // An indexed list is valid only for the current, unchanged rules state.
    // Both paths preserve object-table order and exact phased-in membership.
    pub(super) fn battlefield_static_sources<'a>(
        &'a self,
        sources: Option<&'a [CardId]>,
    ) -> impl Iterator<Item = &'a Object> + 'a {
        let objects = &self.state.rules.objects;
        sources
            .into_iter()
            .flatten()
            .filter_map(move |card| objects.get(card))
            .chain(
                sources
                    .is_none()
                    .then(|| objects.values())
                    .into_iter()
                    .flatten(),
            )
            .filter(|object| object.present_on_battlefield())
    }

    pub(crate) fn current_keywords(&self, object: ObjectId) -> Result<Vec<KeywordAbility>, String> {
        self.current_keywords_with_sources(object, None)
    }

    /// CR 613.1f, 613.7: printed keywords, then layer-6 grants and
    /// removals in timestamp order; a static removal precedes a grant with
    /// the same timestamp, as the grants of a "loses all other abilities"
    /// effect follow its own removal. "Can't have" applies last.
    pub(super) fn current_keywords_with_sources(
        &self,
        object: ObjectId,
        sources: Option<&[CardId]>,
    ) -> Result<Vec<KeywordAbility>, String> {
        use mtg_contracts::kir::Change;
        if self.current(object).is_ok_and(|o| o.hideaway.is_some()) {
            return Ok(vec![]);
        }
        let present = self
            .current(object)
            .is_ok_and(|o| o.zone == Zone::Battlefield);
        let mut keywords =
            if present && self.printed_abilities_lost_with_sources(object, sources)? {
                vec![]
            } else {
                self.copiable_definition(object)
                    .map(|d| d.keywords.clone())
                    .unwrap_or_default()
            };
        if !present {
            return Ok(keywords);
        }
        enum Row<'a> {
            Grant(&'a [KeywordAbility]),
            Remove(&'a [KeywordAbility]),
            RemoveAll,
        }
        // (timestamp, static before resolved, then a static removal before
        // a static grant and resolved effects in creation order).
        let mut rows: Vec<((u64, u8, u64), Row<'_>)> = vec![];
        let mut forbidden: Vec<KeywordAbility> = vec![];
        for (timestamp, key, change) in
            self.static_changes_keyed(object, mtg_contracts::kir::Layer::Ability, sources)?
        {
            // CR 613.7m: simultaneous sources go in APNAP order (one
            // controller's ties are rejected at stabilization).
            let rank = u64::from(self.current(key.source).map_or(0, |o| o.keyword_rank)) << 1;
            match change {
                Change::AddKeywords { keywords } => {
                    rows.push(((timestamp, 0, rank | 1), Row::Grant(keywords)))
                }
                Change::RemoveKeywords { keywords } => {
                    rows.push(((timestamp, 0, rank), Row::Remove(keywords)))
                }
                Change::RemoveAllAbilities { .. } => {
                    rows.push(((timestamp, 0, rank), Row::RemoveAll))
                }
                Change::ForbidKeywords { keywords } => forbidden.extend(keywords.iter().copied()),
                _ => {}
            }
        }
        // CR 122.1b, 613.1f, 613.7c: a keyword counter grants its keyword in
        // layer 6 at the timestamp its kind last received.
        if let Ok(o) = self.current(object) {
            for stack in &o.counters {
                if let mtg_contracts::kir::CounterKind::Keyword { keyword } = &stack.kind {
                    rows.push((
                        (stack.timestamp, 1, 0),
                        Row::Grant(std::slice::from_ref(keyword)),
                    ));
                }
            }
        }
        // CR 702.84a, 611.2c: the granted haste applies for as
        // long as it remains that object, from the moment it entered.
        // CR 702.109a: a spell can also grant haste on completion.
        if let Ok(o) = self.current(object)
            && o.id == object
            && o.zone == Zone::Battlefield
            && o.entry_haste
        {
            const HASTE: &[KeywordAbility] = &[KeywordAbility::Haste];
            let timestamp = o
                .battlefield_entry_timestamp
                .ok_or("missing haste grant timestamp")?;
            rows.push(((timestamp, 1, 0), Row::Grant(HASTE)));
        }
        // CR 611.2c/613.1f/400.7: resolved effects affect only the captured
        // incarnation; source departure does not end an already resolved
        // EOT grant.
        let battlefield_creature = self.is_battlefield_creature(object)?;
        let on_battlefield = self
            .current(object)
            .is_ok_and(|o| o.present_on_battlefield());
        for effect in &self.state.rules.effects {
            let order = (effect.timestamp, 1, 0);
            match &effect.kind {
                ResolvedEffectKind::GrantKeywords {
                    target, keywords, ..
                } if *target == object && battlefield_creature => {
                    rows.push((order, Row::Grant(keywords)));
                }
                ResolvedEffectKind::GrantKeywordsSet {
                    targets, keywords, ..
                } if targets.contains(&object) && on_battlefield => {
                    rows.push((order, Row::Grant(keywords)));
                }
                ResolvedEffectKind::SetCharacteristics {
                    targets, values, ..
                } if targets.contains(&object) && on_battlefield => {
                    rows.push((order, Row::Grant(&values.keywords)));
                }
                _ => {}
            }
        }
        rows.sort_by_key(|(order, _)| *order);
        for (_, row) in rows {
            match row {
                Row::Grant(grants) => {
                    for keyword in grants {
                        if !keywords.contains(keyword) {
                            keywords.push(*keyword);
                        }
                    }
                }
                Row::Remove(removed) => keywords.retain(|k| !removed.contains(k)),
                Row::RemoveAll => keywords.clear(),
            }
        }
        keywords.retain(|k| !forbidden.contains(k));
        Ok(keywords)
    }
    pub(crate) fn has_restriction(
        &self,
        object: ObjectId,
        restriction: CreatureRestriction,
    ) -> Result<bool, String> {
        Ok(self
            .creature_restrictions(object)?
            .any(|r| r == restriction))
    }

    pub(super) fn creature_restrictions(
        &self,
        object: ObjectId,
    ) -> Result<impl Iterator<Item = CreatureRestriction> + '_, String> {
        self.creature_restrictions_with_sources(object, None)
    }

    pub(super) fn creature_restrictions_with_sources<'a>(
        &'a self,
        object: ObjectId,
        sources: Option<&'a [CardId]>,
    ) -> Result<impl Iterator<Item = CreatureRestriction> + 'a, String> {
        use mtg_contracts::kir::CombatRequirement as R;
        Ok(self
            .combat_requirements(object, sources)?
            .filter_map(|rule| match rule {
                R::CantAttack => Some(CreatureRestriction::CantAttack),
                R::CantBlock => Some(CreatureRestriction::CantBlock),
                R::CantAttackOrBlock => Some(CreatureRestriction::CantAttackOrBlock),
                R::CantBeBlocked => Some(CreatureRestriction::CantBeBlocked),
                R::CanBlockOnlyFlying => Some(CreatureRestriction::CanBlockOnlyFlying),
                R::AttackEachCombat
                | R::AttackAsThoughNoDefender
                | R::AssignCombatDamageWithToughness
                | R::AdditionalBlocks(_)
                | R::UnlimitedBlocks => None,
            }))
    }

    /// A failed layer calculation is an error, never "untargetable".
    pub(crate) fn targetable_by(
        &self,
        object: ObjectId,
        controller: PlayerId,
    ) -> Result<bool, String> {
        // CR 702.11b/18a apply only while the ability functions on battlefield.
        let Ok(o) = self.current(object) else {
            return Ok(false);
        };
        if o.phased_out.is_some() {
            return Ok(false);
        }
        if !o.present_on_battlefield() {
            return Ok(true);
        }
        let keywords = self.current_keywords(object)?;
        Ok(!keywords.contains(&KeywordAbility::Shroud)
            && (o.controller == controller || !keywords.contains(&KeywordAbility::Hexproof)))
    }
    pub(super) fn entity_target_legal(
        &self,
        target: TargetEntity,
        entry: &StackInstance,
    ) -> Result<bool, String> {
        self.damage_target_legal(
            target,
            entry.controller,
            !self.program_for(entry).is_ok_and(|program| {
                program
                    .targets
                    .first()
                    .is_none_or(|spec| spec.domain != TargetDomain::PlayerOrPlaneswalker)
            }),
            || self.targeting_characteristics(entry),
        )
    }

    pub(super) fn damage_target_legal<'a>(
        &self,
        target: TargetEntity,
        controller: PlayerId,
        planeswalker_only: bool,
        characteristics: impl FnOnce() -> Result<std::borrow::Cow<'a, Characteristics>, String>,
    ) -> Result<bool, String> {
        Ok(self.entity_legal(target)?
            && match target {
                TargetEntity::Player { .. } => true,
                TargetEntity::Object { object } => {
                    (!planeswalker_only || self.is_battlefield_planeswalker(object))
                        && self.targetable_by(object, controller)?
                        && characteristics()
                            .and_then(|source| self.protected_from(object, &source))
                            .is_ok_and(|protected| !protected)
                }
            })
    }
    pub(crate) fn attachment_sbas(
        &self,
        occurrences: &mut Vec<ProposedEvent>,
    ) -> Result<(), String> {
        for o in self
            .state
            .rules
            .objects
            .values()
            .filter(|o| o.present_on_battlefield())
        {
            // CR 704.5m-p: classify by current types; a permanent that is no
            // longer an Aura or Equipment (CR 205.1a) becomes unattached.
            let current = self.structural_characteristics(o.id)?;
            let attachment = |name: &str| current.subtypes.iter().any(|s| s == name);
            let (aura, equipment) = (attachment("Aura"), attachment("Equipment"));
            if !aura && !equipment {
                if o.attached_to.is_some() {
                    occurrences.push(ProposedEvent::Attach {
                        object: o.id,
                        target: None,
                    });
                }
                continue;
            }
            let printed = &self.copiable_definition(o.id)?.characteristics;
            let subtypes = &printed.subtypes;
            let legal = match o.attached_to {
                Some(AttachmentHost::Player { player }) => {
                    aura && self.aura_enchants_player(o.id)? && self.is_live(player)
                }
                Some(AttachmentHost::Object(target)) => {
                    target != o.id
                        && self
                            .current(target)
                            .is_ok_and(|t| t.present_on_battlefield() && self.is_live(t.controller))
                        && self.attachment_target_type_valid(o.id, target)?
                        && !self.protected_from(target, self.color_layer(o.id)?.as_ref())?
                }
                None => false,
            };
            if legal {
                continue;
            }
            if printed.has_supported_aura_subtypes() && aura {
                occurrences.push(ProposedEvent::Move {
                    object: o.id,
                    destination: Zone::Graveyard {
                        owner: self.state.rules.cards[&o.id.card].owner,
                    },
                });
            } else if subtypes == &["Equipment"] && equipment && o.attached_to.is_some() {
                occurrences.push(ProposedEvent::Attach {
                    object: o.id,
                    target: None,
                });
            }
        }
        Ok(())
    }
}
