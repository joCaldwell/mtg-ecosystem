use super::*;

impl RulesTxn {
    /// Layer 4 (CR 613.1d). A printed characteristic-defining ability
    /// (changeling, CR 702.73a) is already in the copiable values and
    /// applies first (CR 613.3); resolved animations and admitted static
    /// type changes then apply in timestamp order (CR 613.7), so a later
    /// creature-subtype replacement removes every creature type and a later
    /// "is every creature type" restores them.
    #[inline]
    pub(in crate::engine) fn structural_characteristics(
        &self,
        object: ObjectId,
    ) -> Result<std::borrow::Cow<'_, Characteristics>, String> {
        structural_characteristics(self, object)
    }

    /// A proposed spell's values as it would be on the stack (CR 601.3e).
    #[inline]
    pub(in crate::engine) fn proposal_characteristics<'a>(
        &self,
        object: &Object,
        printed: &'a Characteristics,
    ) -> Result<std::borrow::Cow<'a, Characteristics>, String> {
        proposal_characteristics(self, object, printed)
    }

    #[inline]
    pub(crate) fn color_layer(
        &self,
        object: ObjectId,
    ) -> Result<std::borrow::Cow<'_, Characteristics>, String> {
        color_layer(self, object)
    }

    #[inline]
    pub(super) fn color_layer_with_sources(
        &self,
        object: ObjectId,
        sources: Option<&[CardId]>,
    ) -> Result<std::borrow::Cow<'_, Characteristics>, String> {
        color_layer_with_sources(self, object, sources)
    }

    /// CR 604.3, 613.4a, 208.2a: layer 7a. The object's own
    /// characteristic-defining power and toughness apply in every zone and
    /// are read each time the value is looked at. Counts read only layers
    /// 1-6 of other objects (`kir::statics`), so no CDA reads another's
    /// layer-7 result.
    #[inline]
    pub(in crate::engine) fn characteristic_power_toughness(
        &self,
        object: ObjectId,
        c: &mut Characteristics,
    ) -> Result<(), String> {
        characteristic_power_toughness(self, object, c)
    }

    /// The power and toughness `definition`'s characteristic-defining
    /// ability sets for `source` (CR 208.2a, 604.3), which need not be in a
    /// zone yet: a spell as it is proposed reads its proposed face.
    #[inline]
    pub(in crate::engine) fn defined_power_toughness(
        &self,
        source: &Object,
        definition: &Definition,
        c: &mut Characteristics,
    ) -> Result<(), String> {
        defined_power_toughness(self, source, definition, c)
    }

    /// `recipient` is the object a static's member is bound to while its
    /// change applies (CR 611.3a), with that member's variable.
    #[inline]
    pub(super) fn characteristic_amount(
        &self,
        source: &Object,
        amount: &Amount,
        recipient: Option<(u32, ObjectId)>,
    ) -> Result<Quantity, String> {
        characteristic_amount(self, source, amount, recipient)
    }

    /// The objects a characteristic-defining count reads, with their
    /// layer 1-5 characteristics. Tokens cease to exist in graveyards
    /// (CR 111.7); phased-out permanents are treated as though they don't
    /// exist (CR 702.26b).
    #[inline]
    pub(in crate::engine) fn characteristic_set(
        &self,
        source: &Object,
        set: &SetExpr,
    ) -> Result<Vec<(ObjectId, Characteristics)>, String> {
        characteristic_set(self, source, set)
    }

    #[cfg(feature = "testkit")]
    #[inline]
    pub(crate) fn derived_characteristics(
        &self,
        object: ObjectId,
    ) -> Result<Characteristics, String> {
        derived_characteristics(self, object)
    }

    #[inline]
    pub(in crate::engine) fn derived_characteristics_with_sources(
        &self,
        object: ObjectId,
        sources: Option<&[CardId]>,
    ) -> Result<Characteristics, String> {
        derived_characteristics_with_sources(self, object, sources)
    }

    /// A resolved effect row and whether it is pending (CR 611.2b).
    #[inline]
    pub(in crate::engine) fn effect_row(&self, id: EffectId) -> Option<(&ResolvedEffect, bool)> {
        effect_row(self, id)
    }

    /// Every resolved effect a player can see, including one pending
    /// during the resolution that created it (CR 611.2b). Rules readers use
    /// `live_effect_keys`, which never holds a pending effect.
    #[inline]
    pub(crate) fn published_effect_keys(&self) -> Vec<EffectKey> {
        published_effect_keys(self)
    }

    #[inline]
    pub(crate) fn live_effect_keys(&self) -> Vec<EffectKey> {
        live_effect_keys(self)
    }

    #[inline]
    pub(in crate::engine) fn instruction_replacement(
        &self,
        frame: &Resolving,
        task: Option<&crate::engine::kir::Task>,
        rule: &mtg_contracts::kir::ReplacementRule,
    ) -> Result<Option<ResolvedEffectKind>, String> {
        instruction_replacement(self, frame, task, rule)
    }

    #[inline]
    pub(in crate::engine) fn install_replacement(
        &mut self,
        frame: Resolving,
        rule: &mtg_contracts::kir::ReplacementRule,
        until: &Until,
        source_block: u32,
    ) -> Result<(), String> {
        install_replacement(self, frame, rule, until, source_block)
    }

    #[inline]
    pub(in crate::engine) fn commit_resolved_effect(
        &mut self,
        frame: Resolving,
        kind: ResolvedEffectKind,
        until: &Until,
        block: u32,
    ) -> Result<(), String> {
        commit_resolved_effect(self, frame, kind, until, block)
    }

    #[inline]
    pub(in crate::engine) fn create_resolved_effect(
        &mut self,
        origin: (&Resolving, &[u32]),
        kind: ResolvedEffectKind,
        until: &Until,
        block: u32,
    ) -> Result<EventFacts, String> {
        create_resolved_effect(self, origin, kind, until, block)
    }

    /// CR 400.7a: a resolved change on a permanent spell continues on the
    /// permanent it becomes.
    #[inline]
    pub(in crate::engine) fn carry_spell_changes(
        &mut self,
        spell: ObjectId,
        permanent: ObjectId,
    ) -> Result<(), String> {
        carry_spell_changes(self, spell, permanent)
    }
}

fn carry_spell_changes(
    txn: &mut RulesTxn,
    spell: ObjectId,
    permanent: ObjectId,
) -> Result<(), String> {
    let carried: Vec<usize> = txn
        .state
        .rules
        .effects
        .iter()
        .enumerate()
        .filter(|(_, effect)| {
            matches!(&effect.kind, ResolvedEffectKind::Continuous { targets, .. } if targets.contains(&spell))
        })
        .map(|(index, _)| index)
        .collect();
    if carried.is_empty() {
        return Ok(());
    }
    // Each member keeps a handle per seat (`ResolvedEffect::target_handles`).
    let handles = txn.capture_trigger_source_handles(permanent)?;
    for index in carried {
        let effect = &mut txn.rules_mut().effects[index];
        if let ResolvedEffectKind::Continuous {
            targets, changes, ..
        } = &mut effect.kind
        {
            // CR 613.4c: the permanent keeps the spell's own delta.
            let member = targets.iter().position(|t| *t == spell);
            for change in changes.iter_mut() {
                if let ResolvedChange::PowerToughness { deltas } = change {
                    let delta = member
                        .and_then(|m| deltas.get(m))
                        .ok_or("missing member delta")?;
                    deltas.push(delta.clone());
                }
            }
            targets.push(permanent);
            effect.target_handles.extend(handles.iter().cloned());
        }
    }
    Ok(())
}

fn structural_characteristics(
    txn: &RulesTxn,
    object: ObjectId,
) -> Result<std::borrow::Cow<'_, Characteristics>, String> {
    Ok(txn.type_layer(object)?.facts)
}

fn color_layer(
    txn: &RulesTxn,
    object: ObjectId,
) -> Result<std::borrow::Cow<'_, Characteristics>, String> {
    txn.color_layer_with_sources(object, None)
}

fn color_layer_with_sources<'txn>(
    txn: &'txn RulesTxn,
    object: ObjectId,
    sources: Option<&[CardId]>,
) -> Result<std::borrow::Cow<'txn, Characteristics>, String> {
    let mut facts = txn.structural_characteristics(object)?;
    let statics = txn.static_changes_by_source(object, Layer::Color, sources)?;
    let mut colors = vec![];
    for (time, source, change, _) in statics {
        let Change::Colors { op, colors: value } = change else {
            continue;
        };
        let Some(set) = static_colors(txn.current(source.object()?)?, value)? else {
            continue;
        };
        colors.push(((time, Some(txn.source_rank(source))), *op, set));
    }
    let resolved = txn
        .resolved_changes(object)
        .filter_map(|(time, change)| match change {
            ResolvedChange::Colors { op, colors } => Some(((time, None), *op, colors.as_slice())),
            _ => None,
        });
    // CR 613.8a: static color scopes cannot read colors, and a
    // resolved change always affects its captured objects.
    if let Some(colors) = fold_colors(&facts.colors, colors.into_iter().chain(resolved))? {
        facts.to_mut().colors = colors;
    }
    Ok(facts)
}

/// The colors a static's [`Change::Colors`] names: listed, or (CR 607.2d)
/// the source's entry color; none chosen names nothing.
fn static_colors<'a>(
    source: &'a Object,
    value: &'a mtg_contracts::kir::ColorsValue,
) -> Result<Option<&'a [mtg_contracts::Color]>, String> {
    Ok(match value {
        mtg_contracts::kir::ColorsValue::Listed { colors } => Some(colors.as_slice()),
        mtg_contracts::kir::ColorsValue::SourceChosen {} => match &source.entry_selection {
            Some(EntrySelection::Color { color }) => Some(std::slice::from_ref(color)),
            _ => None,
        },
        mtg_contracts::kir::ColorsValue::Chosen { .. }
        | mtg_contracts::kir::ColorsValue::OutsideCommanderIdentity {} => {
            return Err("unsupported static color change".into());
        }
    })
}

/// CR 601.2f, 601.3e: a proposed spell's values as it would be on the
/// stack, under its caster (`object`): its proposed face (`printed`) with
/// the statics that reach spells in layers 4 and 5. No resolved effect
/// has captured it yet (CR 400.7).
fn proposal_characteristics<'a>(
    txn: &RulesTxn,
    object: &Object,
    printed: &'a Characteristics,
) -> Result<std::borrow::Cow<'a, Characteristics>, String> {
    let mut facts = txn.proposal_types(object, printed)?;
    if !txn.global_types()?.zoned {
        return Ok(facts);
    }
    let spell = Object {
        zone: Zone::Stack,
        ..object.clone()
    };
    let setters = txn.land_type_setters(None);
    let mut colors = vec![];
    for (source, key, effect) in txn.indexed_battlefield_statics(None) {
        let StaticEffect::Continuous {
            affects, changes, ..
        } = effect
        else {
            continue;
        };
        // The checker admits a zoned scope only without a condition.
        if !affects
            .zone()
            .is_some_and(|zone| crate::engine::layers::types::zone_reaches(zone, &spell))
            || !changes.iter().any(|c| c.layer() == Layer::Color)
            || !txn.static_matches(affects, source, &spell, &facts, spell.controller)?
            || !txn.static_exists(source, key, Some(Layer::Color), &[], setters)?
        {
            continue;
        }
        for change in changes {
            if let Change::Colors { op, colors: value } = change
                && let Some(set) = static_colors(source, value)?
            {
                let stamp = (
                    source.keyword_timestamp.unwrap_or(0),
                    Some(
                        txn.source_rank(crate::engine::ability_layers::StaticSource::Object(
                            source.id,
                        )),
                    ),
                );
                colors.push((stamp, *op, set));
            }
        }
    }
    if let Some(colors) = fold_colors(&facts.colors, colors.into_iter())? {
        facts.to_mut().colors = colors;
    }
    Ok(facts)
}

/// CR 105.3, 613.7: layer-5 changes in timestamp order (resolved effects
/// after statics with the same timestamp, CR 613.7n; statics of different
/// controllers in APNAP order, CR 613.7m). A set replaces the colors, an add
/// joins them. A same-place pair that doesn't commute (two different sets, or
/// a set and an add) needs an order the rules leave to a choice.
fn fold_colors<'a>(
    base: &[mtg_contracts::Color],
    changes: impl Iterator<Item = (Stamp, ChangeOp, &'a [mtg_contracts::Color])>,
) -> Result<Option<Vec<mtg_contracts::Color>>, String> {
    let mut all: Vec<_> = changes
        .map(|((time, rank), op, set)| ((time, rank.unwrap_or(u8::MAX)), op, set))
        .collect();
    if all.is_empty() {
        return Ok(None);
    }
    all.sort_by_key(|(place, ..)| *place);
    // CR 613.7: changes before the last setter's place cannot decide the
    // result, so only a tie from that place on needs an order.
    let from = all
        .iter()
        .rev()
        .find(|(_, op, _)| *op == ChangeOp::Set)
        .map_or(0, |(last, ..)| {
            all.partition_point(|(place, ..)| place < last)
        });
    let all = &all[from..];
    if all.windows(2).any(|pair| {
        let ((left, lop, lset), (right, rop, rset)) = (&pair[0], &pair[1]);
        left == right
            && !(*lop == ChangeOp::Add && *rop == ChangeOp::Add)
            && (lop, lset) != (rop, rset)
    }) {
        return Err("simultaneous continuous setters require timestamp order".into());
    }
    let mut colors = base.to_vec();
    for (_, op, set) in all {
        match op {
            ChangeOp::Set => colors = set.to_vec(),
            ChangeOp::Add => {
                colors.extend_from_slice(set);
                colors.sort();
                colors.dedup();
            }
        }
    }
    Ok(Some(colors))
}

fn characteristic_power_toughness(
    txn: &RulesTxn,
    object: ObjectId,
    c: &mut Characteristics,
) -> Result<(), String> {
    let Ok(source) = txn.current(object) else {
        return Ok(());
    };
    let definition = txn.copiable_definition(object)?;
    // CR 707.9d: a copy exception that sets the base power and toughness
    // leaves the original's defining ability uncopied.
    if definition
        .static_abilities
        .iter()
        .any(|ability| matches!(ability.effect, StaticEffect::DefinePowerToughness { .. }))
        && txn
            .copiable_values(CopiableView::Live(object))?
            .changes
            .iter()
            .any(mtg_contracts::kir::CopyException::sets_power_toughness)
    {
        return Ok(());
    }
    txn.defined_power_toughness(source, definition, c)
}

fn defined_power_toughness(
    txn: &RulesTxn,
    source: &Object,
    definition: &Definition,
    c: &mut Characteristics,
) -> Result<(), String> {
    let mut lost = None;
    for ability in &definition.static_abilities {
        let StaticEffect::DefinePowerToughness { power, toughness } = &ability.effect else {
            continue;
        };
        if ability.functioning_zone != FunctioningZone::Any {
            continue;
        }
        // CR 613.1f, 613.4a: a CDA removed in layer 6 no longer defines
        // the stat, which keeps its printed value (`*` is 0, CR 208.2a).
        if lost.is_none() {
            lost = Some(txn.printed_abilities_lost(source.id)?);
        }
        if lost == Some(true) {
            return Ok(());
        }
        for (amount, stat) in [(power, &mut c.power), (toughness, &mut c.toughness)] {
            if let (Some(amount), Some(stat)) = (amount, stat.as_mut()) {
                *stat = txn.characteristic_amount(source, amount, None)?;
            }
        }
    }
    Ok(())
}

fn characteristic_amount(
    txn: &RulesTxn,
    source: &Object,
    amount: &Amount,
    recipient: Option<(u32, ObjectId)>,
) -> Result<Quantity, String> {
    let member = |id| {
        let (_, object) = recipient
            .filter(|(bound, _)| *bound == id)
            .ok_or("static member read without its recipient")?;
        txn.current(object)
    };
    Ok(match amount {
        Amount::Fixed { value } => value.clone(),
        // CR 202.3, 707.2, 708.2: mana value is a copiable value, read
        // from the recipient's copiable values (its face-down values
        // while face down; for a split card, both halves'). No KIR
        // change is a layer-1 copy effect (`Change::layer`), so no copy
        // effect changes it.
        Amount::StatOf {
            object: Ref::BoundVar { id },
            stat: mtg_contracts::kir::Stat::ManaValue,
        } => {
            let live = member(*id)?;
            txn.mana_value_of(live.id, &*txn.copiable_characteristics(live)?)
        }
        Amount::CountersOn {
            object,
            counter: Some(kind),
        } => match object {
            Ref::Source => source,
            Ref::BoundVar { id } => member(*id)?,
            _ => return Err("unsupported static counter subject".into()),
        }
        .counter_count(kind),
        Amount::CountPlayers { players } if players.is_opponents_of_you() => {
            Quantity::from(txn.opponents(source.controller).len() as i64)
        }
        Amount::History { query } if query.static_read() => txn.read_history(
            query,
            history_query::HistoryContext::for_controller(source.controller),
        )?,
        Amount::Count { set } => {
            let count = txn.characteristic_set(source, set)?.len();
            Quantity::from(i64::try_from(count).map_err(|_| "CDA count exceeds object limit")?)
        }
        Amount::Times { factor, of } => {
            let mut value = txn.characteristic_amount(source, of, recipient)?;
            value.multiply(factor);
            value
        }
        Amount::Sum { terms } => {
            let mut sum = Quantity::zero();
            for term in terms {
                sum.add(&txn.characteristic_amount(source, term, recipient)?);
            }
            sum
        }
        // CR 202.3: zero when no permanent matches (CR 208.2a).
        greatest @ Amount::Greatest { .. }
            if let Some((set, mtg_contracts::kir::Stat::ManaValue)) = greatest.greatest_stat() =>
        {
            txn.characteristic_set(source, set)?
                .into_iter()
                .map(|(_, c)| c.printed_mana_value())
                .fold(Quantity::zero(), Quantity::max)
        }
        Amount::Devotion { player, colors } if *player == PlayerExpr::static_controller() => {
            txn.devotion(source.controller, colors)?
        }
        Amount::Distinct {
            set,
            characteristic,
        } => distinct_values(
            *characteristic,
            txn.characteristic_set(source, set)?.iter().map(|(_, c)| c),
        )?,
        // CR 903.4f: read only as an activation's locked life cost.
        Amount::CommanderIdentityColors { .. } => {
            return Err("commander identity colors outside an activation's life cost".into());
        }
        _ => return Err("characteristic-defining amount has no evaluation".into()),
    })
}

/// CR 105.1, 205.2a, 205.3i: how many different values of `characteristic`
/// the objects with these characteristics have among them. The static and
/// effect readers share it.
pub(crate) fn distinct_values<'a>(
    characteristic: mtg_contracts::kir::DistinctCharacteristic,
    objects: impl IntoIterator<Item = &'a Characteristics>,
) -> Result<Quantity, String> {
    use mtg_contracts::kir::DistinctCharacteristic as D;
    let mut seen = BTreeSet::new();
    // CR 205.2a: card types are counted over every represented
    // type (`CardKind::CARD_TYPES`, exhaustive by construction).
    let mut types = [false; CardKind::CARD_TYPES.len()];
    for c in objects {
        match characteristic {
            D::CardType => {
                for kind in std::iter::once(c.kind).chain(c.additional_types.iter().copied()) {
                    types[kind.card_type_index()] = true;
                }
            }
            // CR 205.3i: the five basic land types.
            D::BasicLandType => seen.extend(
                c.subtypes
                    .iter()
                    .filter(|s| {
                        matches!(
                            s.as_str(),
                            "Plains" | "Island" | "Swamp" | "Mountain" | "Forest"
                        )
                    })
                    .cloned(),
            ),
            // CR 105.1: colorless is not a color.
            D::Color => seen.extend(
                c.colors
                    .iter()
                    .filter(|color| **color != Color::C)
                    .map(|color| format!("{color:?}")),
            ),
            D::Power => {
                return Err("distinct power requires a layer-7 condition read".into());
            }
        }
    }
    let card_types = types.iter().filter(|counted| **counted).count();
    Ok(Quantity::from((seen.len() + card_types) as i64))
}

fn characteristic_set(
    txn: &RulesTxn,
    source: &Object,
    set: &SetExpr,
) -> Result<Vec<(ObjectId, Characteristics)>, String> {
    let SetExpr::Matching { zone, filter } = set else {
        return Err("characteristic-defining set has no evaluation".into());
    };
    let mut members = Vec::new();
    for target in txn.objects_for_static_counts() {
        let present = match (zone, target.zone) {
            (ZoneExpr::Battlefield, _) => target.present_on_battlefield(),
            (ZoneExpr::Graveyards, Zone::Graveyard { .. }) => true,
            (ZoneExpr::Graveyard { of }, Zone::Graveyard { owner })
            | (ZoneExpr::Hand { of }, Zone::Hand { owner }) => {
                txn.static_player(of, source.controller, owner)
            }
            _ => false,
        };
        if !present
            || (target.zone != Zone::Battlefield
                && txn.state.rules.tokens.contains_key(&target.id.card))
        {
            continue;
        }
        let characteristics = txn.color_layer(target.id)?;
        if txn.static_predicate(
            filter,
            Holder::of(source),
            target,
            &characteristics,
            target.controller,
        )? {
            members.push((target.id, characteristics.into_owned()));
        }
    }
    Ok(members)
}

#[cfg(feature = "testkit")]
fn derived_characteristics(txn: &RulesTxn, object: ObjectId) -> Result<Characteristics, String> {
    txn.derived_characteristics_with_sources(object, None)
}

fn derived_characteristics_with_sources(
    txn: &RulesTxn,
    object: ObjectId,
    sources: Option<&[CardId]>,
) -> Result<Characteristics, String> {
    let mut c = txn.color_layer_with_sources(object, sources)?.into_owned();
    // CR 208.3, 301.7a–b: outside the battlefield, retain printed
    // stats. On the battlefield, layer 4 determines their availability.
    if txn.current(object)?.zone == Zone::Battlefield && !c.has_type(CardKind::Creature) {
        c.power = None;
        c.toughness = None;
    }
    txn.characteristic_power_toughness(object, &mut c)?;
    let summary = txn.static_summary();
    let has_effects = !txn.state.rules.effects.is_empty();
    let is_creature = c.has_type(CardKind::Creature);
    if is_creature && (summary.unresolved || summary.layer_pt_set || has_effects) {
        let statics = txn.static_changes_by_source(object, Layer::PowerToughnessSet, sources)?;
        // CR 613.4b: a setter can leave either characteristic alone.
        // A setter is fixed or reads its recipient's mana value (CR
        // 611.3a), so none reads a layer-7 result (CR 613.8a).
        let base = |power_stat| -> Result<Option<Quantity>, String> {
            let mut setters = Vec::new();
            for (time, source, change, member) in &statics {
                let Change::SetPowerToughness { power, toughness } = change else {
                    continue;
                };
                let Some(amount) = (if power_stat { power } else { toughness }) else {
                    continue;
                };
                let value = match amount.as_fixed() {
                    Some(value) => value.clone(),
                    None => txn.characteristic_amount(
                        txn.current(source.object()?)?,
                        amount,
                        member.map(|member| (member, object)),
                    )?,
                };
                setters.push(((*time, Some(txn.source_rank(*source))), value));
            }
            let resolved = txn.resolved_changes(object).filter_map(|(time, change)| {
                let ResolvedChange::SetPowerToughness { power, toughness } = change else {
                    return None;
                };
                Some((
                    (time, None),
                    if power_stat { power } else { toughness }.as_ref()?.clone(),
                ))
            });
            latest_setter(setters.into_iter().chain(resolved))
        };
        if let Some(power) = base(true)? {
            c.power = Some(power);
        }
        if let Some(toughness) = base(false)? {
            c.toughness = Some(toughness);
        }
    }
    // CR 122.1a / 613.4c: counters and additive effects share layer 7c.
    if let Some(o) = txn.current_opt(object) {
        let has_plus = !o.plus_one_counters.is_zero();
        let minus = if o.counters.is_empty() {
            None
        } else {
            let count = o.counter_count(&mtg_contracts::kir::CounterKind::MinusOneMinusOne);
            (!count.is_zero()).then_some(count)
        };
        if has_plus || minus.is_some() {
            if let Some(p) = c.power.as_mut() {
                if has_plus {
                    p.add(&o.plus_one_counters);
                }
                if let Some(m) = &minus {
                    p.subtract(m);
                }
            }
            if let Some(t) = c.toughness.as_mut() {
                if has_plus {
                    t.add(&o.plus_one_counters);
                }
                if let Some(m) = &minus {
                    t.subtract(m);
                }
            }
        }
    }
    // CR 208.3, 613.4c: a static P/T modification applies to an object
    // only while it is a creature. A creature that stops being one but
    // keeps its abilities (a type change without CR 305.7's ability loss)
    // still generates the change, which then applies to nothing.
    let modifications =
        if is_creature && (summary.unresolved || summary.layer_pt_mod || has_effects) {
            txn.static_changes_by_source(object, Layer::PowerToughnessModify, sources)?
        } else {
            Vec::new()
        };
    for (_, source, change, member) in modifications {
        if let Change::PowerToughness { power, toughness } = change {
            // CR 608.2h, 611.3a, 613.4c: a counted modification ("+1/+1
            // for each ...") is recounted whenever the stat is read. Its
            // count may read public counters and live opponents, but
            // never a layer-7 result (CR 613.8a).
            // An emblem's modification is fixed (`kir::emblem_static_supported`).
            let delta = |amount: &Amount| match amount.as_fixed() {
                Some(value) => Ok(value.clone()),
                None => txn.characteristic_amount(
                    txn.current(source.object()?)?,
                    amount,
                    member.map(|member| (member, object)),
                ),
            };
            c.power.as_mut().ok_or("static power")?.add(&delta(power)?);
            c.toughness
                .as_mut()
                .ok_or("static toughness")?
                .add(&delta(toughness)?);
        }
    }
    let mut switched = false;
    for e in &txn.state.rules.effects {
        // CR 208.3a, 611.2c, 613.4c: a resolved modification applies to its
        // captured incarnation while that object is a creature.
        let ResolvedEffectKind::Continuous {
            targets, changes, ..
        } = &e.kind
        else {
            continue;
        };
        let Some(member) = targets.iter().position(|t| *t == object) else {
            continue;
        };
        if !c.has_type(CardKind::Creature) {
            continue;
        }
        for change in changes {
            match change {
                ResolvedChange::PowerToughness { deltas } => {
                    let delta = deltas.get(member).ok_or("missing member delta")?;
                    c.power.as_mut().ok_or("modified power")?.add(&delta.power);
                    c.toughness
                        .as_mut()
                        .ok_or("modified toughness")?
                        .add(&delta.toughness);
                }
                ResolvedChange::SwitchPowerToughness => switched = !switched,
                _ => {}
            }
        }
    }
    // CR 613.4d, 613.7: layer 7d holds only switches and applies after every
    // 7c change whatever its timestamp, so an even number of them cancels.
    if switched {
        std::mem::swap(&mut c.power, &mut c.toughness);
    }
    Ok(c)
}

fn effect_row(txn: &RulesTxn, id: EffectId) -> Option<(&ResolvedEffect, bool)> {
    let rules = &txn.state.rules;
    let started = rules.effects.iter().find(|e| e.id == id);
    started.map(|e| (e, false)).or_else(|| {
        let pending = rules.pending_effects.iter().find(|e| e.id == id);
        pending.map(|e| (e, true))
    })
}

fn published_effect_keys(txn: &RulesTxn) -> Vec<EffectKey> {
    let rules = &txn.state.rules;
    let mut ids: Vec<_> = rules
        .effects
        .iter()
        .chain(&rules.pending_effects)
        .filter(|e| match &e.kind {
            // CR 611.2f: a spent `next` spell rule no longer waits for a
            // spell; only the spell it named reads it.
            ResolvedEffectKind::SpellRule { spent_by, .. } => spent_by.is_none(),
            // CR 400.7: a permission to play listed cards does nothing once
            // each has left, whoever could see them.
            ResolvedEffectKind::PlayPermission { objects, .. } => {
                objects.is_empty() || objects.iter().any(|&id| txn.current(id).is_ok())
            }
            _ => true,
        })
        .map(|e| e.id)
        .collect();
    ids.sort();
    ids.into_iter()
        .map(|id| EffectKey::Resolved { id })
        .chain(
            txn.pending_delayed_triggers()
                .into_iter()
                .map(|key| EffectKey::Delayed {
                    creator: key.creator,
                    cursor: key.cursor,
                }),
        )
        .collect()
}

fn live_effect_keys(txn: &RulesTxn) -> Vec<EffectKey> {
    txn.state
        .rules
        .effects
        .iter()
        .map(|e| EffectKey::Resolved { id: e.id })
        .collect()
}

fn instruction_replacement(
    txn: &RulesTxn,
    frame: &Resolving,
    task: Option<&crate::engine::kir::Task>,
    rule: &mtg_contracts::kir::ReplacementRule,
) -> Result<Option<ResolvedEffectKind>, String> {
    use mtg_contracts::kir::ReplacementRule;
    match rule {
        ReplacementRule::Damage { prevention } => txn.prevention_kind(frame, prevention),
        ReplacementRule::Destruction { what } => Ok(txn
            .regeneration_target(frame, what)?
            .map(|target| ResolvedEffectKind::RegenerationShield { target })),
        ReplacementRule::Destroyed { .. } => {
            Err("only a printed static ability replaces destructions".into())
        }
        ReplacementRule::Move {
            from, to, instead, ..
        } => {
            let affects = match rule
                .battlefield_exile_subject()
                .ok_or("unchecked move replacement")?
            {
                MoveSubject::Target { target } => {
                    let slot = target as usize;
                    if frame.legal_targets.get(slot) != Some(&true) {
                        return Ok(None);
                    }
                    let target = *txn
                        .bound_object_target(txn.entry(frame.stack_id)?, slot)
                        .ok_or("missing move replacement target")?;
                    if !txn
                        .current(target)
                        .is_ok_and(Object::present_on_battlefield)
                    {
                        return Ok(None);
                    }
                    MoveSubject::Target { target }
                }
                MoveSubject::Matching { filter } => MoveSubject::Matching { filter },
                MoveSubject::Captured {
                    objects: step,
                    filter,
                } => {
                    // CR 120.8, 400.7: actual damage after prevention, never
                    // the intended recipients or their later incarnations.
                    let objects = txn.step_objects(task.ok_or("missing damage sequence")?, step)?;
                    if objects.is_empty() {
                        return Ok(None);
                    }
                    MoveSubject::Captured { objects, filter }
                }
            };
            Ok(Some(ResolvedEffectKind::MoveReplacement {
                affects,
                from: from.clone(),
                to: to.clone(),
                instead: instead.clone(),
            }))
        }
    }
}

fn install_replacement(
    txn: &mut RulesTxn,
    frame: Resolving,
    rule: &mtg_contracts::kir::ReplacementRule,
    until: &Until,
    source_block: u32,
) -> Result<(), String> {
    match txn.instruction_replacement(&frame, None, rule)? {
        Some(kind) => txn.commit_resolved_effect(frame, kind, until, source_block),
        None => txn.finish_instruction(frame, InstructionOutcome::Effect { actual: None }),
    }
}

fn commit_resolved_effect(
    txn: &mut RulesTxn,
    frame: Resolving,
    kind: ResolvedEffectKind,
    until: &Until,
    block: u32,
) -> Result<(), String> {
    let actual = txn.create_resolved_effect((&frame, &[]), kind, until, block)?;
    txn.finish_instruction(
        frame,
        InstructionOutcome::Effect {
            actual: Some(actual),
        },
    )
}

/// CR 611.2: `path` is the node address of the performing step in the
/// instruction at `frame.cursor` ([`mtg_contracts::kir::Node::performed_once_at`]),
/// empty for a top-level instruction.
fn create_resolved_effect(
    txn: &mut RulesTxn,
    (frame, path): (&Resolving, &[u32]),
    kind: ResolvedEffectKind,
    until: &Until,
    block: u32,
) -> Result<EventFacts, String> {
    let effect = resolved_effect(txn, (frame, path), kind, until, block)?;
    txn.commit(
        ProposedEvent::CreateEffect {
            effect: Box::new(effect),
        },
        txn.instruction_cause(frame, block)?,
    )
}

/// CR 611.2e, 613.7n: the Move owns this effect, with its successor's
/// handles. No nested commit or later occurrence.
pub(in crate::engine) fn entry_effect(
    txn: &mut RulesTxn,
    successor: ObjectId,
    block: u32,
) -> Result<Box<ResolvedEffect>, String> {
    let frame = txn.kernel_root()?.clone();
    let entry = txn.entry(frame.stack_id)?;
    let changes = txn
        .program_for(entry)?
        .instructions
        .get(frame.cursor as usize)
        .and_then(Instruction::verb)
        .and_then(Verb::entry_changes)
        .ok_or("entry effect without a move")?;
    let kind = entry_kind(changes, successor)?;
    let effect = resolved_effect(txn, (&frame, &[]), kind, &Until::Indefinite, block)?;
    damage::install_entry_effect(txn, effect, successor)
}

pub(super) fn entry_kind(
    changes: &[mtg_contracts::kir::Change],
    successor: ObjectId,
) -> Result<ResolvedEffectKind, String> {
    Ok(ResolvedEffectKind::Continuous {
        targets: vec![successor],
        changes: changes
            .iter()
            .map(|change| {
                RulesTxn::fixed_resolved_change(change, 1)?
                    .ok_or_else(|| "nonfixed entrant characteristic".to_string())
            })
            .collect::<Result<_, _>>()?,
        announced_x: None,
    })
}

fn resolved_effect(
    txn: &mut RulesTxn,
    (frame, path): (&Resolving, &[u32]),
    kind: ResolvedEffectKind,
    until: &Until,
    block: u32,
) -> Result<ResolvedEffect, String> {
    let handles = match &txn.entry(frame.stack_id)?.kind {
        StackKind::Activated { source_handles, .. }
        | StackKind::Triggered { source_handles, .. } => source_handles.clone(),
        StackKind::Spell => txn.entry(frame.stack_id)?.effect_source_handles.clone(),
    };
    let target_handles = match kind.bound_objects() {
        EffectObjects::Each(targets) => {
            let capacity = txn.event_group_limit();
            if targets.len() > capacity {
                return Err(txn.capacity_error(RuleFault::EventGroupCapacityExceeded {
                    capacity,
                    requested: targets.len(),
                }));
            }
            let mut handles = Vec::new();
            for target in targets {
                handles.extend(txn.capture_trigger_source_handles(*target)?);
            }
            handles
        }
        EffectObjects::One(target) => txn.capture_trigger_source_handles(target)?,
        EffectObjects::None => vec![],
    };
    let entry = txn.entry(frame.stack_id)?;
    let granted = entry.kind.granted_origin();
    let source_key = entry.program_key()?;
    let fallback = granted.map_or(source_key, |granted| granted.key);
    let face = txn.program_face(entry).filter(|face| *face != fallback);
    let activated_ability = entry.kind.activated();
    let effect = ResolvedEffect {
        target_handles,
        id: EffectId(txn.state.rules.next_effect_id),
        timestamp: txn.state.rules.timestamps.next(),
        origin: EffectOrigin {
            activated_ability,
            granted,
            source_key,
            face,
            stack_id: frame.stack_id,
            source: txn.entry(frame.stack_id)?.source_id()?,
            controller: txn.entry(frame.stack_id)?.controller,
            source_handles: handles,
            cursor: frame.cursor,
            path: path.to_vec(),
            source_block: block,
        },
        duration: EffectDuration {
            until: until.clone(),
            turn: txn.state.rules.turn.number,
        },
        kind,
    };
    Ok(effect)
}
