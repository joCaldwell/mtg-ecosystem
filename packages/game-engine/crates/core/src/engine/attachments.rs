//! Finite attachments; pinned CR 301.5, 303.4, 701.3, 702.6/11/18,
//! 611.3a, 613.1f/4c, 704.5m/n and 603.10a.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
// One equip can begin an otherwise empty-stack episode. Four Rancors can
// each enter the graveyard once per episode; recasting requires an empty stack.

impl RulesTxn {
    /// CR 301.5a/d: Equipment alone qualifies, regardless of controller.
    #[inline]
    pub(super) fn bears(&self, object: &Object, attachment: &str) -> Result<bool, String> {
        bears(self, object, |kind, _| kind == attachment)
    }

    /// CR 700.9: the one "modified" reader, shared by the query, static and
    /// resolution readers. `controller` is the permanent's controller as
    /// the caller reads it.
    #[inline]
    pub(crate) fn is_modified(
        &self,
        object: &Object,
        controller: PlayerId,
    ) -> Result<bool, String> {
        is_modified(self, object, controller)
    }

    /// Only the inner permanent-completion movement changes; the caller still
    /// owns stack removal, completion history, priority and stabilization.
    #[inline]
    pub(super) fn finish_spell_aura_entry(
        &mut self,
        source: ObjectId,
        controller: PlayerId,
        target: AttachmentHost,
        stack_id: StackId,
    ) -> Result<(), String> {
        finish_spell_aura_entry(self, source, controller, target, stack_id)
    }

    /// CR 303.4f–i, 608.3c: either a choice made on entry or the legal
    /// target of a resolving Aura spell establishes its attachment.
    #[inline]
    pub(super) fn aura_may_enter(
        &self,
        object: ObjectId,
        target: AttachmentHost,
        controller: PlayerId,
    ) -> Result<bool, String> {
        aura_may_enter(self, object, target, controller)
    }

    /// CR 301.5e, 702.16d: whether the Equipment card `object` may enter
    /// attached to `host`.
    pub(super) fn equipment_may_enter(
        &self,
        object: ObjectId,
        host: AttachmentHost,
    ) -> Result<bool, String> {
        equipment_may_enter(self, object, host)
    }

    /// CR 303.4a, 702.5a: whether an Aura with `aura`'s values enchants a
    /// player. The caller names the moment: a live Aura's copiable values, or
    /// a card's printed face.
    #[inline]
    pub(super) fn aura_enchants_player(aura: &Definition) -> bool {
        aura_enchants_player(aura)
    }

    /// CR 301.5, 303.4c/e, 701.3: whether the attachment `source` may be
    /// attached to `target`: an Equipment's creature, or what an Aura's
    /// enchant restriction allows under its current controller. Exact
    /// incarnation, battlefield presence and spell targetability belong to
    /// the caller. In particular, gaining Hexproof/Shroud never ends an
    /// existing attachment.
    ///
    /// CR 704.5p: a creature can't stay attached, so the state check asks
    /// [`Self::may_stay_attached`].
    #[inline]
    pub(crate) fn attachment_legal(
        &self,
        source: ObjectId,
        target: ObjectId,
    ) -> Result<bool, String> {
        attachment_legal(self, source, target)
    }

    #[inline]
    fn may_stay_attached(&self, source: ObjectId, target: ObjectId) -> Result<bool, String> {
        Ok(
            !(self.structural_characteristics(source)?).has_type(CardKind::Creature)
                && attachment_legal(self, source, target)?,
        )
    }

    /// CR 303.4a/c/e/f, 702.5a: whether the enchant restriction of an Aura
    /// with `aura`'s values allows the permanent `candidate`, with `you` the
    /// Aura's controller: its current one on the battlefield, or the one it
    /// enters under. The caller names the moment of `aura`, as for
    /// `aura_enchants_player`. The restriction is decided exactly; an
    /// undecided one is an engine error.
    #[inline]
    pub(in crate::engine) fn enchant_allows(
        &self,
        aura: &Definition,
        candidate: ObjectId,
        you: PlayerId,
    ) -> Result<bool, String> {
        enchant_allows(self, printed_enchant(aura), candidate, you)
    }

    #[inline]
    pub(crate) fn validate_attachment_state(&self) -> Result<(), String> {
        validate_attachment_state(self)
    }

    /// The distinct names of the keywords an object has now.
    #[inline]
    pub(crate) fn current_keywords(&self, object: ObjectId) -> Result<Vec<KeywordAbility>, String> {
        current_keywords(self, object)
    }

    /// [`Self::current_keywords`] with each one's number and quality.
    #[inline]
    pub(crate) fn current_keyword_values(&self, object: ObjectId) -> Result<Vec<Keyword>, String> {
        Ok(current_abilities(self, object, None)?.keywords)
    }

    /// CR 613.1f, 613.7: printed keywords, then the layer-6 rows
    /// ([`Self::ability_rows`]) in order. "Can't have" applies last.
    #[inline]
    pub(super) fn current_keywords_with_sources(
        &self,
        object: ObjectId,
        sources: Option<&[CardId]>,
    ) -> Result<Vec<KeywordAbility>, String> {
        current_keywords_with_sources(self, object, sources)
    }

    /// A failed layer calculation is an error, never "untargetable".
    #[inline]
    pub(crate) fn targetable_by(
        &self,
        object: ObjectId,
        controller: PlayerId,
    ) -> Result<bool, String> {
        targetable_by(self, object, controller)
    }

    /// CR 702.11c, 702.18a: whether a spell or ability `controller`
    /// controls may target `player`. Every player-target site reads this.
    #[inline]
    pub(crate) fn player_targetable_by(
        &self,
        player: PlayerId,
        controller: PlayerId,
    ) -> Result<bool, String> {
        player_targetable_by(self, player, controller)
    }

    /// CR 704.5m-p: check a single candidate permanent already screened by
    /// the stabilization sweep, preserving exact object-table order.
    #[inline]
    pub(crate) fn attachment_sba_for(
        &self,
        object: &Object,
        current: &Characteristics,
        occurrences: &mut Vec<ProposedEvent>,
    ) -> Result<(), String> {
        attachment_sba_for(self, object, current, occurrences)
    }

    #[inline]
    pub(crate) fn attachment_sbas(
        &self,
        occurrences: &mut Vec<ProposedEvent>,
    ) -> Result<(), String> {
        attachment_sbas(self, occurrences)
    }
}

/// CR 701.3d, 702.26b: whether `object` is on the battlefield and attached to
/// something, so it can become unattached.
pub(super) fn attached(txn: &RulesTxn, object: ObjectId) -> bool {
    (txn.current(object)).is_ok_and(|row| row.present_on_battlefield() && row.attached_to.is_some())
}

/// CR 301.5c, 702.151b: whether `object` is an Equipment that can be attached
/// while it is a creature, which it then stops being.
pub(super) fn reconfigures(txn: &RulesTxn, object: ObjectId) -> Result<bool, String> {
    txn.has_keyword(object, KeywordAbility::Reconfigure)
}

/// Whether `definition` has reconfigure of its own.
pub(super) fn prints_reconfigure(definition: &Definition) -> bool {
    (definition.keywords.iter()).any(|k| k.name == KeywordAbility::Reconfigure)
}

/// CR 702.103b: whether `object` is bestowed: a permanent that entered so, or
/// a spell cast, or copied from one cast, with an option that makes it an Aura.
pub(super) fn bestowed(txn: &RulesTxn, object: &Object) -> bool {
    let spell = || {
        let stack = &txn.state.rules.stack;
        let entry = (stack.iter().rev())
            .find(|entry| entry.kind.is_spell() && entry.source == Some(object.id))?;
        let chosen = entry.declaration.chosen();
        let definition = (!chosen.is_empty()).then(|| txn.stack_definition(entry).ok())??;
        Some(chooses_aura(definition, chosen))
    };
    object.bestowed || object.zone == Zone::Stack && spell() == Some(true)
}

/// CR 702.103b: whether an option among `chosen` makes the spell an Aura.
pub(super) fn chooses_aura(definition: &Definition, chosen: &[cast::ChosenOption]) -> bool {
    let makes_aura = |row: &cast::ChosenOption| {
        (row.option.resolve(definition)).is_some_and(CastOption::makes_aura)
    };
    chosen.iter().any(makes_aura)
}

/// CR 702.103b, d: `object` as it would be cast with the option that makes it
/// an Aura, when its card has one.
pub(super) fn as_bestowed(object: &Object, definition: &Definition) -> Option<Object> {
    definition.bestows().then(|| Object {
        bestowed: true,
        ..object.clone()
    })
}

/// CR 303.4a, 702.103b: the enchant ability of `object`, whose copiable values
/// are `definition`, as the spec of what it may enchant.
fn enchant_spec<'d>(
    txn: &RulesTxn,
    object: &Object,
    definition: &'d Definition,
) -> Option<&'d TargetSpec> {
    static CREATURE: std::sync::LazyLock<TargetSpec> =
        std::sync::LazyLock::new(TargetSpec::enchant_creature);
    match bestowed(txn, object) {
        true => Some(&CREATURE),
        false => printed_enchant(definition),
    }
}

/// The printed enchant ability of a card that is an Aura.
fn printed_enchant(definition: &Definition) -> Option<&TargetSpec> {
    (definition.characteristics.is_aura()).then(|| definition.spell.as_ref()?.targets.first())?
}

fn finish_spell_aura_entry(
    txn: &mut RulesTxn,
    source: ObjectId,
    controller: PlayerId,
    target: AttachmentHost,
    stack_id: StackId,
) -> Result<(), String> {
    let spell = txn.current(source)?;
    if spell.controller != controller {
        return Err("Aura completion controller mismatch".into());
    }
    let bestowed = bestowed(txn, spell);
    txn.commit_entry_batch(
        BatchCause::SpellCompletion {
            stack_id,
            player: controller,
            source,
            resolved: true,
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
                bestowed,
                ..Default::default()
            },
        )],
    )?;
    Ok(())
}
fn aura_may_enter(
    txn: &RulesTxn,
    object: ObjectId,
    target: AttachmentHost,
    controller: PlayerId,
) -> Result<bool, String> {
    let source = txn.current(object)?;
    let characteristics = txn.structural_characteristics(object)?;
    let owner = txn.state.rules.cards[&object.card].owner;
    let chosen = source.zone == Zone::Exile
        || matches!(source.zone, Zone::Library { owner: p } | Zone::Graveyard { owner: p } | Zone::Hand { owner: p } if p == owner);
    Ok((source.zone == Zone::Stack || chosen)
        && characteristics.is_aura()
        && !characteristics.has_type(CardKind::Creature)
        && txn.is_live(source.controller)
        && match target {
            AttachmentHost::Object(target) => {
                txn.current(target)
                    .is_ok_and(|o| o.present_on_battlefield() && txn.is_live(o.controller))
                    && enchant_allows(
                        txn,
                        enchant_spec(txn, source, txn.copiable_definition(object)?),
                        target,
                        controller,
                    )?
                    && if chosen {
                        !txn.protected_from_object(target, object)?
                    } else {
                        let aura = txn.color_layer(object)?;
                        txn.targetable_by(target, source.controller)?
                            && !txn.target_barred(
                                target,
                                &effects::TargetedBy {
                                    spell: true,
                                    controller: source.controller,
                                    source: &aura,
                                    source_controller: None,
                                },
                            )?
                    }
            }
            AttachmentHost::Player { player } => {
                RulesTxn::aura_enchants_player(txn.copiable_definition(object)?)
                    && txn.is_live(player)
                    && !txn.player_protected_from(player, &characteristics, controller, None)?
                    && (chosen || txn.player_targetable_by(player, source.controller)?)
            }
        })
}
fn equipment_may_enter(
    txn: &RulesTxn,
    object: ObjectId,
    host: AttachmentHost,
) -> Result<bool, String> {
    let equipment = txn.structural_characteristics(object)?;
    let Some(host) = host.object().filter(|_| equipment.has_subtype("Equipment")) else {
        return Ok(false);
    };
    Ok(object != host
        && (txn.current(host))
            .is_ok_and(|o| o.present_on_battlefield() && txn.is_live(o.controller))
        && txn.attachment_legal(object, host)?
        && !txn.protected_from_object(host, object)?)
}
fn aura_enchants_player(definition: &Definition) -> bool {
    printed_enchant(definition).is_some_and(|spec| spec.is_player())
}
fn attachment_legal(txn: &RulesTxn, source: ObjectId, target: ObjectId) -> Result<bool, String> {
    let definition = txn.copiable_definition(source)?;
    // CR 301.5c, 303.4d: neither a creature nor a permanent that
    // lost its attachment subtype can attach, but for an Equipment with
    // reconfigure.
    let current = txn.structural_characteristics(source)?;
    if current.has_type(CardKind::Creature)
        && !(current.has_subtype("Equipment") && reconfigures(txn, source)?)
    {
        return Ok(false);
    }
    if current.has_subtype("Equipment") {
        return Ok(txn
            .structural_characteristics(target)?
            .has_type(CardKind::Creature));
    }
    if current.has_subtype("Aura") {
        let source = txn.current(source)?;
        let spec = enchant_spec(txn, source, definition);
        return enchant_allows(txn, spec, target, source.controller);
    }
    Ok(false)
}
fn enchant_allows(
    txn: &RulesTxn,
    enchant: Option<&TargetSpec>,
    candidate: ObjectId,
    you: PlayerId,
) -> Result<bool, String> {
    let Some((spec, [kind])) = enchant
        .filter(|spec| spec.permanent().is_some())
        .map(|spec| (spec, spec.things.as_slice()))
    else {
        return Ok(false);
    };
    if !spec.is_enchant_restriction() {
        return Err("unadmitted enchant restriction".into());
    }
    match described::Binder::you(you).is_kind(txn, candidate, kind)? {
        crate::query::Tri::Yes => Ok(true),
        crate::query::Tri::No => Ok(false),
        crate::query::Tri::Unknown => Err("undecided enchant restriction".into()),
    }
}
/// The times and rank one object row records, live or saved with a cast.
pub(super) fn validate_row_times(txn: &RulesTxn, o: &Object) -> Result<(), String> {
    let timestamps = txn.state.rules.timestamps;
    // CR 613.7m: an APNAP position among the game's seats.
    if usize::from(o.keyword_rank) >= txn.state.rules.players.len() {
        return Err("snapshot timestamp rank invariant".into());
    }
    let needs_timestamp = o.zone == Zone::Battlefield
        || ability_layers::public_zone(o.zone).is_some()
            && o.exiled_face_down.is_none()
            && ability_layers::public_grantor(txn.physical_definition(o.id.card)?, o.zone);
    if o.keyword_timestamp.is_some() != needs_timestamp
        || (o.zone != Zone::Battlefield && o.battlefield_entry_timestamp.is_some())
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
    if o.suspected_at.is_some() != o.marks.has(MarkName::Suspected)
        || o.suspected_at.is_some_and(|t| !timestamps.contains(t))
    {
        return Err("snapshot suspected timestamp invariant".into());
    }
    Ok(())
}
fn validate_attachment_state(txn: &RulesTxn) -> Result<(), String> {
    if txn.state.rules.timestamps.next() == 0 {
        return Err("snapshot timestamp counter invariant".into());
    }
    for o in txn.state.rules.objects.values() {
        validate_row_times(txn, o)?;
        let Some(target) = o.attached_to else {
            continue;
        };
        if let AttachmentHost::Player { player } = target {
            if o.zone != Zone::Battlefield
                || !txn.is_live(o.controller)
                || !txn.seating().has(player)
                || !RulesTxn::aura_enchants_player(txn.copiable_definition(o.id)?)
            {
                return Err("snapshot player attachment invariant".into());
            }
            continue;
        }
        let target = target.object().ok_or("missing attachment object")?;
        // A departed/moved target can remain recorded until CR 704.5m/n.
        // Never follow its successor or accept an invented future target.
        let known_target = txn.state.rules.objects.get(&target.card).map_or_else(
            || {
                txn.state
                    .rules
                    .cards
                    .get(&target.card)
                    .is_some_and(|c| !txn.is_live(c.owner))
            },
            |current| {
                current.id.incarnation > target.incarnation
                    || (current.id == target && current.zone == Zone::Battlefield)
            },
        );
        // Only a printed Aura or Equipment attaches; one whose type a
        // layer-4 effect removed waits for CR 704.5p (checked below).
        if o.zone != Zone::Battlefield
            || !txn.is_live(o.controller)
            || o.id == target
            || !(o.bestowed
                || (txn
                    .copiable_definition(o.id)?
                    .characteristics
                    .subtypes
                    .iter())
                .any(|s| s == "Equipment" || s == "Aura"))
            || !known_target
        {
            return Err("snapshot attachment invariant".into());
        }
    }
    // Illegal attachments may exist during resolution. A priority request
    // proves stabilization finished, so every applicable SBA was applied.
    if matches!(txn.state.rules.frame, Frame::Priority) {
        let mut pending = Vec::new();
        txn.attachment_sbas(&mut pending)?;
        if !pending.is_empty() {
            return Err("unstabilized attachment at priority".into());
        }
    }
    Ok(())
}
fn current_keywords(txn: &RulesTxn, object: ObjectId) -> Result<Vec<KeywordAbility>, String> {
    txn.current_keywords_with_sources(object, None)
}
fn current_keywords_with_sources(
    txn: &RulesTxn,
    object: ObjectId,
    sources: Option<&[CardId]>,
) -> Result<Vec<KeywordAbility>, String> {
    Ok(current_abilities(txn, object, sources)?.keywords)
}

/// What the layer-6 fold keeps of each keyword: only its name, which most
/// rules ask for, or all of it.
pub(super) trait Held: From<KeywordAbility> {
    fn of(keyword: &Keyword) -> Self;
    fn name(&self) -> KeywordAbility;
    fn joins(&self, held: &[Self]) -> bool;
}
impl Held for KeywordAbility {
    fn of(keyword: &Keyword) -> Self {
        keyword.name
    }
    fn name(&self) -> KeywordAbility {
        *self
    }
    fn joins(&self, held: &[Self]) -> bool {
        !held.contains(self)
    }
}
impl Held for Keyword {
    fn of(keyword: &Keyword) -> Self {
        keyword.clone()
    }
    fn name(&self) -> KeywordAbility {
        self.name
    }
    fn joins(&self, held: &[Self]) -> bool {
        Keyword::joins(self, held)
    }
}

pub(super) struct CurrentAbilities<K = KeywordAbility> {
    pub keywords: Vec<K>,
    pub qualities: Vec<mtg_contracts::kir::Pred>,
    /// CR 702.16k: the players it has protection from.
    pub players: Vec<PlayerId>,
}

impl<K: Held> CurrentAbilities<K> {
    /// What `object` has before layer 6; and whether that changes it.
    fn printed(
        txn: &RulesTxn,
        object: ObjectId,
        sources: Option<&[CardId]>,
    ) -> Result<(Self, bool), String> {
        let mut held = Self {
            keywords: vec![],
            qualities: vec![],
            players: vec![],
        };
        let current = txn.current(object).ok();
        if current.is_some_and(|o| o.exiled_face_down.is_some()) {
            return Ok((held, false));
        }
        let present = current.is_some_and(|o| o.zone == Zone::Battlefield);
        if !present || !txn.printed_abilities_lost_with_sources(object, sources)? {
            if present {
                let definition = txn.copiable_definition(object)?;
                held.qualities.clone_from(&definition.protection_qualities);
            }
            for keyword in txn.copiable_keywords(object)?.iter() {
                held.add(K::of(keyword));
            }
        }
        // CR 400.7a, 611.2c: a captured spell already has its grant on
        // the stack. CR 122.1b: keyword counters also work on exiled cards.
        let layered = current
            .is_some_and(|o| matches!(o.zone, Zone::Battlefield | Zone::Stack | Zone::Exile));
        Ok((held, layered))
    }

    fn add(&mut self, keyword: K) {
        if keyword.joins(&self.keywords) {
            self.keywords.push(keyword);
        }
    }

    /// CR 613.1f, 613.7: both forms of protection share the same timestamp
    /// fold.
    fn fold<'r, 'a: 'r>(
        &mut self,
        rows: impl IntoIterator<Item = &'r ability_layers::AbilityRow<'a>>,
        forbidden: &[KeywordAbility],
    ) {
        use ability_layers::AbilityRow;
        for row in rows {
            match row {
                AbilityRow::Grant(grants) => {
                    for keyword in *grants {
                        self.add(K::of(keyword));
                    }
                }
                AbilityRow::GrantName(name) => self.add((*name).into()),
                AbilityRow::Remove(removed) => {
                    (self.keywords).retain(|k| !removed.iter().any(|r| k.name().counts_as(*r)))
                }
                AbilityRow::Protection {
                    qualities: grants, ..
                } => {
                    for quality in grants.iter() {
                        if let Some(name) = mtg_contracts::kir::ProtectionFrom::keyword(quality) {
                            self.add(name.into());
                        } else if !self.qualities.contains(quality) {
                            self.qualities.push(quality.clone());
                        }
                    }
                }
                AbilityRow::FromPlayer(player) => {
                    if !self.players.contains(player) {
                        self.players.push(*player);
                    }
                }
                AbilityRow::RemoveAll => {
                    self.keywords.clear();
                    self.qualities.clear();
                    self.players.clear();
                }
                AbilityRow::GrantAbility(..) | AbilityRow::Borrow(..) | AbilityRow::CantBlock => {}
            }
        }
        (self.keywords).retain(|k| !forbidden.iter().any(|f| k.name().counts_as(*f)));
    }
}

pub(super) fn current_abilities<K: Held>(
    txn: &RulesTxn,
    object: ObjectId,
    sources: Option<&[CardId]>,
) -> Result<CurrentAbilities<K>, String> {
    let (mut held, layered) = CurrentAbilities::printed(txn, object, sources)?;
    if layered {
        let (rows, forbidden) = txn.ability_rows(object, sources)?;
        held.fold(&rows, &forbidden);
    }
    Ok(held)
}

/// CR 613.8b: what `object` has once only these `rows` have applied.
pub(super) fn folded_abilities<'r, 'a: 'r, K: Held>(
    txn: &RulesTxn,
    object: ObjectId,
    sources: Option<&[CardId]>,
    rows: impl IntoIterator<Item = &'r ability_layers::AbilityRow<'a>>,
    forbidden: &[KeywordAbility],
) -> Result<CurrentAbilities<K>, String> {
    let (mut held, _) = CurrentAbilities::printed(txn, object, sources)?;
    held.fold(rows, forbidden);
    Ok(held)
}

fn targetable_by(txn: &RulesTxn, object: ObjectId, controller: PlayerId) -> Result<bool, String> {
    // CR 702.11b/18a apply only while the ability functions on battlefield.
    let Ok(o) = txn.current(object) else {
        return Ok(false);
    };
    if o.phased_out.is_some() {
        return Ok(false);
    }
    if !o.present_on_battlefield() {
        return Ok(true);
    }
    let keywords = txn.current_keywords(object)?;
    Ok(!keywords.contains(&KeywordAbility::Shroud)
        && (o.controller == controller || !keywords.contains(&KeywordAbility::Hexproof)))
}
fn player_targetable_by(
    txn: &RulesTxn,
    player: PlayerId,
    controller: PlayerId,
) -> Result<bool, String> {
    // CR 702.11c: in Commander every other player is an opponent.
    let keywords = txn.player_keywords(player, None)?;
    Ok(!keywords.contains(&KeywordAbility::Shroud)
        && (player == controller || !keywords.contains(&KeywordAbility::Hexproof)))
}
/// CR 702.16n: omit only the granting Aura's exempt effect for this
/// attachment check. A second instance of protection can still remove it.
fn protection_detaches(
    txn: &RulesTxn,
    target: ObjectId,
    attachment: &Object,
    aura: bool,
) -> Result<bool, String> {
    use mtg_contracts::kir::Keeps;
    let (rows, forbidden) = txn.ability_rows(target, None)?;
    let applicable = rows.iter().filter(|row| match row {
        ability_layers::AbilityRow::Protection {
            keeps: Keeps::ThisAura,
            source,
            ..
        } => *source != Some(attachment.id),
        ability_layers::AbilityRow::Protection {
            keeps: Keeps::Auras,
            ..
        } => !aura,
        _ => true,
    });
    let held = folded_abilities::<KeywordAbility>(txn, target, None, applicable, &forbidden)?;
    Ok(held.protects(
        txn.color_layer(attachment.id)?.as_ref(),
        attachment.controller,
    ))
}

fn attachment_sbas(txn: &RulesTxn, occurrences: &mut Vec<ProposedEvent>) -> Result<(), String> {
    let mut present = vec![];
    for o in txn
        .state
        .rules
        .objects
        .values()
        .filter(|o| o.present_on_battlefield())
    {
        // CR 704.5m-p: classify by current types; a permanent that is no
        // longer an Aura or Equipment (CR 205.1a) becomes unattached.
        let current = txn.structural_characteristics(o.id)?;
        attachment_sba_for(txn, o, &current, occurrences)?;
        present.push((o, current));
    }
    older_roles(txn, &present, occurrences)
}

/// CR 303.7a, 704.5z: of the Roles one player controls on a permanent, all
/// but the newest go to their owners' graveyards. Roles attached at the same
/// time were made by one instruction and are alike, so which of those stays
/// makes no difference (CR 613.7m).
pub(super) fn older_roles(
    txn: &RulesTxn,
    present: &[(&Object, std::borrow::Cow<'_, Characteristics>)],
    occurrences: &mut Vec<ProposedEvent>,
) -> Result<(), String> {
    let mut newest = BTreeMap::<_, &Object>::new();
    for (role, current) in present {
        if role.attached_to.is_none() || !current.has_subtype("Role") {
            continue;
        }
        let held = newest
            .entry((role.attached_to, role.controller))
            .or_insert(role);
        let age = |role: &Object| (role.attachment_timestamp, role.id);
        let older = match age(role).cmp(&age(held)) {
            std::cmp::Ordering::Equal => continue,
            std::cmp::Ordering::Less => role,
            std::cmp::Ordering::Greater => std::mem::replace(held, role),
        };
        let goes = |event: &ProposedEvent| matches!(event, ProposedEvent::Move { object, .. } if *object == older.id);
        if !occurrences.iter().any(goes) {
            occurrences.push(ProposedEvent::Move {
                object: older.id,
                destination: Zone::Graveyard {
                    owner: txn.card_owner(older.id.card).ok_or("missing role owner")?,
                },
            });
        }
    }
    Ok(())
}

fn attachment_sba_for(
    txn: &RulesTxn,
    o: &Object,
    current: &Characteristics,
    occurrences: &mut Vec<ProposedEvent>,
) -> Result<(), String> {
    if o.attached_to.is_none()
        && !current.has_type(CardKind::Enchantment)
        && !current.has_type(CardKind::Artifact)
    {
        return Ok(());
    }
    let attachment = |name: &str| current.subtypes.iter().any(|s| s == name);
    let (aura, equipment) = (attachment("Aura"), attachment("Equipment"));
    if !aura && !equipment {
        if o.attached_to.is_some() {
            occurrences.push(ProposedEvent::Attach {
                object: o.id,
                target: None,
            });
        }
        return Ok(());
    }
    let legal = match o.attached_to {
        Some(AttachmentHost::Player { player }) => {
            aura && RulesTxn::aura_enchants_player(txn.copiable_definition(o.id)?)
                && txn.is_live(player)
                && !txn.player_protected_from(
                    player,
                    txn.color_layer(o.id)?.as_ref(),
                    o.controller,
                    None,
                )?
        }
        Some(AttachmentHost::Object(target)) => {
            target != o.id
                && txn
                    .current(target)
                    .is_ok_and(|t| t.present_on_battlefield() && txn.is_live(t.controller))
                && txn.may_stay_attached(o.id, target)?
                && !protection_detaches(txn, target, o, aura)?
        }
        None => false,
    };
    if legal {
        return Ok(());
    }
    if aura && !o.bestowed {
        occurrences.push(ProposedEvent::Move {
            object: o.id,
            destination: Zone::Graveyard {
                owner: txn.card_owner(o.id.card).ok_or("missing aura owner")?,
            },
        });
    } else if o.attached_to.is_some() {
        // CR 702.103f: a bestowed Aura stays, unlike another (CR 704.5m).
        occurrences.push(ProposedEvent::Attach {
            object: o.id,
            target: None,
        });
    }
    Ok(())
}

/// CR 700.9, 122.1, 301.5a, 303.4e: a permanent with any counter on it
/// (loyalty included), an Equipment attached to it whoever controls it, or
/// an Aura attached to it that its controller controls. Attachments are
/// classified by their layer-4 subtypes (CR 704.5m-p reads the same). No
/// static below the ability layer reads `Modified` (contracts
/// `kir::statics`), so reading layers 1-4 here never re-enters a pass
/// that asks it.
fn is_modified(txn: &RulesTxn, object: &Object, controller: PlayerId) -> Result<bool, String> {
    Ok(object.present_on_battlefield()
        && (object.counters_of(None) > Quantity::zero()
            || bears(txn, object, |kind, who| {
                kind == "Equipment" || kind == "Aura" && who == controller
            })?))
}

/// Whether something attached to `object` has a subtype `fits` takes, with
/// who controls it.
fn bears(
    txn: &RulesTxn,
    object: &Object,
    fits: impl Fn(&str, PlayerId) -> bool,
) -> Result<bool, String> {
    if !object.present_on_battlefield() {
        return Ok(false);
    }
    for card in txn.state.rules.objects.battlefield_cards() {
        let attachment = &txn.state.rules.objects[card];
        if !attachment.present_on_battlefield() || !attachment.is_attached_to(object.id) {
            continue;
        }
        let current = txn.structural_characteristics(attachment.id)?;
        if (current.subtypes.iter()).any(|kind| fits(kind, attachment.controller)) {
            return Ok(true);
        }
    }
    Ok(false)
}
