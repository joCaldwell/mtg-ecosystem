use super::*;

impl RulesTxn {
    #[inline]
    pub(super) fn catalog_verbs(&self) -> impl Iterator<Item = &mtg_contracts::kir::Verb> {
        catalog_verbs(self)
    }

    /// Every change a continuous static ability of the catalog can make.
    #[inline]
    pub(super) fn static_change_vocabulary(&self) -> impl Iterator<Item = &Change> {
        static_change_vocabulary(self)
    }

    /// Every change a resolving continuous effect of the catalog can make.
    #[inline]
    pub(super) fn resolved_change_vocabulary(&self) -> impl Iterator<Item = &Change> {
        resolved_change_vocabulary(self)
    }

    /// Every change a static or resolving continuous effect can make.
    #[inline]
    pub(super) fn continuous_change_vocabulary(&self) -> impl Iterator<Item = &Change> {
        continuous_change_vocabulary(self)
    }

    #[inline]
    pub(super) fn historical_chosen_colors(&self, colors: &[mtg_contracts::Color]) -> bool {
        historical_chosen_colors(self, colors)
    }

    // CR 510.2, 613.1f: the captured keywords include resolved and static
    // grants. A static grant can disappear after capture. Admission bounds
    // the historical vocabulary, and restore replays the actual capture.
    #[inline]
    pub(super) fn historical_granted_keyword(&self, keyword: KeywordAbility) -> bool {
        historical_granted_keyword(self, keyword)
    }

    /// `validate_characteristic_identity` for captured facts, whose transform
    /// count names the face they were captured with (CR 712.15).
    /// CR 122.1, 608.2h: retained counters feed last-known reads, so they
    /// hold only admitted kinds, exactly as a permanent's own counters do.
    #[inline]
    pub(crate) fn validate_fact_counters(fact: &ObjectBefore) -> Result<(), String> {
        validate_fact_counters(fact)
    }

    #[inline]
    pub(crate) fn validate_fact_identity(&self, fact: &ObjectBefore) -> Result<(), String> {
        validate_fact_identity(self, fact)
    }

    // Copiable identity is immutable within each incarnation except for the
    // face a transforming permanent has up, which `transforms` records.
    // Independent replay proves the continuous changes present at the
    // capture boundary.
    #[inline]
    pub(crate) fn validate_characteristic_identity(
        &self,
        view: CopiableView<'_>,
        zone: Zone,
        c: &Characteristics,
    ) -> Result<(), String> {
        validate_characteristic_identity(self, view, zone, c)
    }

    // CR 104.3a/800.4a, 510.2, 608.2h: from attachments-v1 an Aura owned by
    // another player can leave with its conceding owner while prepared damage
    // awaits a choice. The frozen characteristics and keywords stay
    // authoritative; departure-invariant facts must still match.
    #[inline]
    pub(in crate::engine) fn frozen_damage_source_matches(
        &self,
        frozen: &ObjectBefore,
        current: ObjectBefore,
    ) -> bool {
        frozen_damage_source_matches(self, frozen, current)
    }

    #[inline]
    pub(super) fn validate_source_appearance(
        &self,
        damage: &PreparedDamage,
        fact: &ObjectBefore,
    ) -> Result<(), String> {
        validate_source_appearance(self, damage, fact)
    }

    #[inline]
    pub(in crate::engine) fn prepared_damage_source_matches(
        &self,
        damage: &PreparedDamage,
        current: ObjectBefore,
    ) -> bool {
        prepared_damage_source_matches(self, damage, current)
    }

    #[inline]
    pub(crate) fn validate_damage_group(&self, tx: &DamageGroup) -> Result<(), String> {
        validate_damage_group(self, tx)
    }
}

/// Every program of the catalog: printed spells and abilities, and the
/// abilities statics grant in quotes (CR 113.10a).
fn catalog_programs(txn: &RulesTxn) -> impl Iterator<Item = &mtg_contracts::SpellProgram> {
    // CR 611.2c: even a spell cast from an inset copy can grant a
    // keyword. Inspect all compiled programs, independently of cast offers.
    txn.prepared
        .catalog
        .definitions
        .iter()
        .flat_map(|d| {
            std::iter::once(d)
                .chain(d.back_face.as_deref())
                .chain(d.fused.as_deref())
        })
        .flat_map(|d| {
            d.spell_programs()
                .chain(d.activated.iter().flat_map(|ability| ability.programs()))
                .chain(d.triggered.iter().flat_map(|ability| ability.programs()))
                .chain(d.granted_activated().flat_map(|ability| ability.programs()))
                .chain(d.granted_triggered().flat_map(|ability| ability.programs()))
        })
}

/// Every action of the catalog's programs, also one under a condition, a
/// choice or a loop.
fn catalog_verbs(txn: &RulesTxn) -> impl Iterator<Item = &mtg_contracts::kir::Verb> {
    catalog_programs(txn)
        .flat_map(|p| &p.instructions)
        .flat_map(|Instruction::Kernel { node, .. }| {
            let mut verbs = Vec::new();
            node.each_node(&mut |node| {
                if let Node::Do(verb) = node {
                    verbs.push(verb);
                }
            });
            verbs
        })
}

fn static_change_vocabulary(txn: &RulesTxn) -> impl Iterator<Item = &Change> {
    // CR 701.54c: facts can outlive The Ring, whose owner's count stays.
    let rules = &txn.state.rules;
    let ring = (rules.emblems.iter()).any(|e| e.source == emblems::EmblemSource::Ring)
        || rules
            .players
            .iter()
            .any(|p| p.temptations != Quantity::zero());
    let ring = if ring { ring::abilities().1 } else { &[] };
    txn.prepared
        .catalog
        .definitions
        .iter()
        .flat_map(|d| d.static_abilities.iter().chain(d.emblem_statics()))
        .chain(ring)
        .filter_map(|a| match &a.effect {
            StaticEffect::Continuous { changes, .. } => Some(changes),
            _ => None,
        })
        .flatten()
}

fn resolved_change_vocabulary(txn: &RulesTxn) -> impl Iterator<Item = &Change> {
    txn.catalog_verbs()
        .filter_map(|verb| match verb {
            Verb::Continuous { changes, .. } => Some(changes.as_slice()),
            _ => verb.entry_changes(),
        })
        .flatten()
}

fn continuous_change_vocabulary(txn: &RulesTxn) -> impl Iterator<Item = &Change> {
    txn.static_change_vocabulary()
        .chain(txn.resolved_change_vocabulary())
}

/// CR 105.4, 608.2d: `colors` could have been named by a decided color
/// choice of the catalog whose effect saves them, including one inside an
/// ability a resolved effect grants in quotes (CR 113.10a).
fn historical_chosen_colors(txn: &RulesTxn, colors: &[mtg_contracts::Color]) -> bool {
    let resolved_grants =
        txn.resolved_change_vocabulary()
            .flat_map(|change| -> Vec<&mtg_contracts::SpellProgram> {
                match change {
                    Change::GrantAbility {
                        ability: mtg_contracts::kir::GrantedAbility::Activated(ability),
                    } => ability.programs().collect(),
                    Change::GrantAbility {
                        ability: mtg_contracts::kir::GrantedAbility::Triggered(ability),
                    } => ability.programs().collect(),
                    _ => Vec::new(),
                }
            });
    catalog_programs(txn)
        .chain(resolved_grants)
        .flat_map(|p| &p.instructions)
        .any(|Instruction::Kernel { node, .. }| {
            node.any_node(&mut |node| {
                matches!(node, Node::Choose {
                        chooser: mtg_contracts::kir::ChoiceBy::Decision { .. },
                        domain: mtg_contracts::kir::ChoiceDomain::Value {
                            kind: mtg_contracts::kir::ValueDomain::Colors { minimum, maximum },
                        },
                        ..
                    } if mtg_contracts::kir::colors_within(colors, *minimum, *maximum))
            })
        })
}

fn historical_granted_keyword(txn: &RulesTxn, keyword: KeywordAbility) -> bool {
    historical_grant(txn, |change| {
        change.grants_keywords() && change.possible_keywords().contains(&keyword)
    })
}

fn historical_grant(txn: &RulesTxn, grants: impl Fn(&Change) -> bool + Copy) -> bool {
    // CR 611.2c: a grant can also come from a nested step,
    // including a grant on a player action's creation result.

    txn.static_change_vocabulary().any(grants)
        || catalog_programs(txn).flat_map(|p| &p.instructions).any(
            |Instruction::Kernel { node, .. }| {
                node.any_verb(&mut |verb| match verb {
                    Verb::Continuous { changes, .. } => changes.iter().any(grants),
                    _ => verb
                        .entry_changes()
                        .is_some_and(|changes| changes.iter().any(grants)),
                })
            },
        )
}

fn validate_fact_counters(fact: &ObjectBefore) -> Result<(), String> {
    if !tokens::counter_kinds_admitted(&fact.counters) {
        return Err("captured counter kind admission".into());
    }
    if fact.plus_one_counters.is_negative()
        || fact.loyalty_counters.is_negative()
        || !tokens::counter_stacks_valid(&fact.counters)
    {
        return Err("captured counter facts".into());
    }
    Ok(())
}

fn validate_fact_identity(txn: &RulesTxn, fact: &ObjectBefore) -> Result<(), String> {
    history_query::validate_receipt(
        txn,
        fact.object,
        fact.zone,
        fact.completion_costs.as_deref(),
    )?;
    let seats = txn.state.rules.players.len();
    if let Some(destination) = fact.attacked
        && (fact.zone != Zone::Battlefield
            || !fact.characteristics.has_type(CardKind::Creature)
            || match destination {
                DamageRecipient::Player { player } => {
                    !txn.state.rules.original_seating.contains(&player)
                }
                DamageRecipient::Permanent { object } => {
                    !txn.state.rules.cards.contains_key(&object.card)
                }
            })
    {
        return Err("invalid captured attack destination".into());
    }
    if !fact.designations.valid(fact.zone, seats)
        || !fact.effective_designations.valid(fact.zone, seats)
        || fact.designations.monstrous != fact.effective_designations.monstrous
        || fact.designations.prepared != fact.effective_designations.prepared
        || fact.designations.unlocked != fact.effective_designations.unlocked
        || (fact.designations.ring_bearer && fact.phased_out.is_none())
            != fact.effective_designations.ring_bearer
        || !fact
            .designations
            .goaders
            .iter()
            .all(|p| fact.effective_designations.goaders.contains(p))
    {
        return Err("captured object designations".into());
    }
    RulesTxn::validate_fact_counters(fact)?;
    txn.validate_characteristic_identity(fact.view(), fact.zone, &fact.characteristics)
}

fn validate_characteristic_identity(
    txn: &RulesTxn,
    view: CopiableView<'_>,
    zone: Zone,
    c: &Characteristics,
) -> Result<(), String> {
    let CopiableView::Fact {
        source,
        transforms,
        face_down,
        copy,
        lock,
    } = view
    else {
        return Err("characteristic identity reads captured facts".into());
    };
    // CR 709.5: facts that kept no lock state match any state a
    // battlefield Room can have.
    if lock.is_none()
        && zone == Zone::Battlefield
        && txn.copiable_values(view)?.definition.room.is_some()
    {
        let mut result = Err("captured Room facts match no lock state".to_owned());
        for lock in crate::engine::rooms::LockState::ALL {
            let view = CopiableView::Fact {
                source,
                transforms,
                face_down,
                copy,
                lock: Some(lock),
            };
            result = validate_characteristic_identity(txn, view, zone, c);
            if result.is_ok() {
                break;
            }
        }
        return result;
    }
    // CR 707.5: an entry copy exists only on the battlefield.
    if copy.is_some() && zone != Zone::Battlefield {
        return Err("captured copy facts off the battlefield".into());
    }
    // CR 707.9a: captured copied values name real faces and gained abilities.
    if copy.is_some_and(|copy| !copy.valid(txn)) {
        return Err("captured copy facts name unknown values".into());
    }
    let definition = txn.physical_definition(source.card)?;
    if transforms > 0 && !definition.transforms() {
        return Err("captured facts transformed a card that does not transform".into());
    }
    // CR 708.2: face-down facts have the face-down copiable values. Any
    // card can be manifested face down (CR 701.40a), never transformed.
    if face_down.is_some() && transforms > 0
        || matches!(face_down, Some(FaceDown::Listed(_)))
            && (zone != Zone::Battlefield || txn.state.rules.tokens.contains_key(&source.card))
    {
        return Err("captured face-down facts for a card that cannot be face down".into());
    }
    let values = txn.copiable_values(view)?;
    let mut base = if face_down.is_none()
        && copy.is_none()
        && definition.layout == FaceLayout::Split
        && zone != Zone::Stack
        && values.lock().is_none()
    {
        if source.face != CardFace::Front {
            return Err("captured split half outside the stack".into());
        }
        definition.card_characteristics().into_owned()
    } else {
        // CR 707.9b: the copy exceptions are copiable values.
        values.characteristics()?.into_owned()
    };
    // CR 208.3: on the battlefield only a creature has power and toughness;
    // elsewhere an object has its printed values.
    let has_stats =
        c.has_type(CardKind::Creature) || (zone != Zone::Battlefield && base.power.is_some());
    if has_stats != c.power.is_some() || c.power.is_some() != c.toughness.is_some() {
        return Err("modified source has invalid stat shape".into());
    }
    // Replay authenticates which provider existed at the original capture.
    base.power = c.power.clone();
    base.toughness = c.toughness.clone();
    let vocabulary = || txn.continuous_change_vocabulary();
    if zone == Zone::Battlefield
        && c.legendary
        && !base.legendary
        && vocabulary().any(|change| {
            matches!(
                change,
                Change::AddSupertype {
                    supertype: mtg_contracts::kir::Supertype::Legendary
                }
            )
        })
    {
        base.legendary = true;
    }
    // CR 205.1a: a subtype setter cannot replace card types. Check
    // additions and losses against the admitted card-type changes before
    // dropping subtypes whose corresponding card type was removed.
    if (base.kind != c.kind || base.additional_types != c.additional_types)
        && vocabulary().any(|change| {
            matches!(
                change,
                Change::SetCardTypes { .. } | Change::RemoveCardTypes { .. }
            )
        })
    {
        let kinds_ok = std::iter::once(c.kind)
            .chain(c.additional_types.iter().copied())
            .all(|kind| {
                base.has_type(kind)
                    || vocabulary().any(|change| match change {
                        Change::AddTypes { kinds } | Change::SetCardTypes { kinds } => {
                            kinds.contains(&kind)
                        }
                        _ => false,
                    })
            });
        let removals_ok = std::iter::once(base.kind)
            .chain(base.additional_types.iter().copied())
            .all(|kind| {
                c.has_type(kind)
                    || vocabulary().any(|change| match change {
                        Change::RemoveCardTypes { kinds } => kinds.contains(&kind),
                        Change::SetCardTypes { kinds } => !kinds.contains(&kind),
                        _ => false,
                    })
            });
        if !kinds_ok
            || !removals_ok
            || c.additional_types.contains(&c.kind)
            || c.additional_types
                .windows(2)
                .any(|kinds| kinds[0] >= kinds[1])
        {
            return Err("historical type outside admitted type replacement".into());
        }
        base.kind = c.kind;
        base.additional_types.clone_from(&c.additional_types);
        crate::engine::layers::types::retain_correlated_subtypes(&mut base);
    }
    if (base.additional_types != c.additional_types || base.colors != c.colors)
            && (base.additional_types.iter().any(|kind| !c.has_type(*kind))
                || c.additional_types.contains(&c.kind)
                || c.additional_types.windows(2).any(|kinds| kinds[0] >= kinds[1])
                || c.additional_types.iter().any(|kind| {
                    !base.has_type(*kind)
                        && !vocabulary().any(|change| matches!(change, Change::AddTypes { kinds } if kinds.contains(kind)))
                })
                || (base.colors != c.colors
                    && !vocabulary().any(|change| match change {
                        // CR 105.3: added colours join whatever the object
                        // already had, so any result can follow an add.
                        Change::Colors { op: mtg_contracts::kir::ChangeOp::Add, .. } => true,
                        Change::Colors { colors: mtg_contracts::kir::ColorsValue::SourceChosen {}, .. } => {
                            // CR 105.1: an entry choice names one color.
                            matches!(c.colors.as_slice(), [color] if *color != mtg_contracts::Color::C)
                        }
                        Change::Colors { colors, .. } => colors.listed() == Some(c.colors.as_slice()),
                        _ => false,
                    })
                    && !txn.historical_chosen_colors(&c.colors)))
        {
            return Err("historical type or color outside admitted static changes".into());
        }
    // CR 205.1a-b, 205.3d, 305.7: replay proves the provider at
    // capture. Bound each difference by the same family and recipient
    // rules as layer 4, even when a card type was also replaced.
    use crate::engine::layers::types::{change_takes_effect, family_contains};
    let setters = || {
        vocabulary().filter_map(|change| match change {
            Change::Subtypes {
                op: ChangeOp::Set,
                family,
                ..
            } if change_takes_effect(change, c) => Some(*family),
            _ => None,
        })
    };
    if base.subtypes != c.subtypes {
        let gains_ok = c.subtypes.iter().all(|s| {
            base.subtypes.contains(s)
                || vocabulary().any(|change| {
                    matches!(change, Change::Subtypes { family, subtypes, .. }
                    if subtypes.contains(s) && family_contains(*family, s)
                        && change_takes_effect(change, c))
                })
        });
        let losses_ok = base
            .subtypes
            .iter()
            .all(|s| c.subtypes.contains(s) || setters().any(|family| family_contains(family, s)));
        if !gains_ok || !losses_ok {
            return Err("historical subtype outside admitted changes".into());
        }
        base.subtypes.clone_from(&c.subtypes);
    }
    // CR 613.1d: a layer-4 static can make the object every creature
    // type, and a resolved creature-subtype replacement can remove it.
    if base.all_creature_types != c.all_creature_types {
        let gained = c.all_creature_types
            && c.can_have_creature_types()
            && vocabulary().any(|change| matches!(change, Change::AllCreatureTypes));
        let lost =
            !c.all_creature_types && setters().any(|family| family == SubtypeFamily::Creature);
        if !gained && !lost {
            return Err("historical creature types outside admitted changes".into());
        }
        base.all_creature_types = c.all_creature_types;
    }
    base.additional_types.clone_from(&c.additional_types);
    base.colors.clone_from(&c.colors);
    if base != *c {
        return Err("modified source changed printed identity".into());
    }
    Ok(())
}

fn frozen_damage_source_matches(
    _txn: &RulesTxn,
    frozen: &ObjectBefore,
    current: ObjectBefore,
) -> bool {
    ObjectBefore {
        designations: frozen.designations.clone(),
        effective_designations: frozen.effective_designations.clone(),
        transforms: frozen.transforms,
        face_down: frozen.face_down,
        characteristics: frozen.characteristics.clone(),
        keywords: frozen.keywords.clone(),
        plus_one_counters: frozen.plus_one_counters.clone(),
        counters: frozen.counters.clone(),
        // Reversible-row facts outside the damage source's consumed identity.
        loyalty_counters: frozen.loyalty_counters.clone(),
        loyalty_used_turn: frozen.loyalty_used_turn,
        attached_to: frozen.attached_to,
        attachment_timestamp: frozen.attachment_timestamp,
        phased_out: frozen.phased_out,
        exiled_face_down: frozen.exiled_face_down,
        exile_permission: frozen.exile_permission,
        ..current
    } == *frozen
}

fn validate_source_appearance(
    txn: &RulesTxn,
    damage: &PreparedDamage,
    fact: &ObjectBefore,
) -> Result<(), String> {
    txn.validate_fact_identity(fact)?;
    if fact.controller.0 >= 4
        || fact.default_controller.0 >= 4
        || fact.marked_damage.is_negative()
        || txn
            .state
            .rules
            .cards
            .get(&fact.object.card)
            .is_none_or(|c| c.owner != fact.owner)
        || (fact.attack_ready && !damage.source.attack_ready)
        || (fact.controller != damage.source.controller && fact.zone != Zone::Battlefield)
        || (ObjectBefore {
            transforms: fact.transforms,
            face_down: fact.face_down,
            controller: fact.controller,
            // CR 702.30a: a control change restarts control history.
            control_upkeeps: fact.control_upkeeps,
            attack_ready: fact.attack_ready,
            characteristics: fact.characteristics.clone(),
            keywords: fact.keywords.clone(),
            plus_one_counters: fact.plus_one_counters.clone(),
            counters: fact.counters.clone(),
            loyalty_counters: fact.loyalty_counters.clone(),
            loyalty_used_turn: fact.loyalty_used_turn,
            attached_to: fact.attached_to,
            attachment_timestamp: fact.attachment_timestamp,
            phased_out: fact.phased_out,
            exiled_face_down: fact.exiled_face_down,
            exile_permission: fact.exile_permission,
            ..damage.source.clone()
        }) != *fact
    {
        return Err("invalid replacement source identity/consumed facts".into());
    }
    Ok(())
}

fn prepared_damage_source_matches(
    txn: &RulesTxn,
    damage: &PreparedDamage,
    current: ObjectBefore,
) -> bool {
    if txn.frozen_damage_source_matches(&damage.source, current.clone()) {
        return true;
    }
    // Only the bounded fact refreshed by a typed ControlChanged can
    // justify changed control/readiness. Every other consumed fact remains
    // bound, and coherent historical lies still require input replay.
    damage.source_appearance.as_deref().is_some_and(|latest| {
        txn.validate_source_appearance(damage, latest).is_ok()
            && txn.frozen_damage_source_matches(latest, current)
    })
}

/// CR 120.1, 615, 702.16e: an intrinsic protection row's protector, read
/// from the facts kept as the damage was prevented, never the live object
/// (it may have left): the recipient itself, on the battlefield then, and a
/// permanent that could be dealt damage, by the executor's own type test
/// (`damageable_permanent_type`). Marked damage is a mark, not a type
/// (CR 120.6), so it is only checked for sign.
fn kept_protector(
    txn: &RulesTxn,
    d: &PreparedDamage,
    source: ObjectId,
    protector: &ObjectBefore,
) -> bool {
    d.recipient == (DamageRecipient::Permanent { object: source })
        && protector.object == source
        && protector.zone == Zone::Battlefield
        && RulesTxn::damageable_permanent_type(&protector.characteristics)
        && protector.controller.0 < 4
        && protector.default_controller.0 < 4
        && !protector.marked_damage.is_negative()
        && txn
            .state
            .rules
            .cards
            .get(&source.card)
            .is_some_and(|card| card.owner == protector.owner)
}

fn validate_damage_group(txn: &RulesTxn, tx: &DamageGroup) -> Result<(), String> {
    let existing_limit = txn
        .damage_limit()
        .saturating_mul(txn.effect_limit().saturating_add(2));
    // Static damage abilities are bounded by the unique (event, ability)
    // prefix below; each needs a distinct live battlefield ability.
    let applications = tx
        .applications
        .iter()
        .filter(|a| !matches!(a.effect, EffectKey::StaticAbility { .. }))
        .count();
    if tx.entries.is_empty()
            || tx.entries.len() > txn.damage_limit()
            // At most one additional intrinsic source per original occurrence.
            || applications > existing_limit.saturating_add(tx.entries.len())
            || (applications > existing_limit && tx.applications.iter().filter(|a|
                !matches!(a.effect, EffectKey::IntrinsicProtectionFromEverything { .. }
                    | EffectKey::IntrinsicProtectionFromColor { .. }
                    | EffectKey::IntrinsicProtectionFromQuality { .. }
                    | EffectKey::ShieldCounter { .. }
                    | EffectKey::StaticAbility { .. })
            ).count() > existing_limit)

            || tx.id.0 >= txn.state.rules.next_damage_transaction_id
    {
        return Err("damage transaction resource/identity invariant".into());
    }
    if tx.kind == DamageKind::Combat {
        RulesTxn::validate_combat_player_members(
            tx.entries
                .iter()
                .map(|d| (d.source.object, &d.original_recipient)),
        )?;
    }
    for (i, d) in tx.entries.iter().enumerate() {
        let physical = txn
            .state
            .rules
            .cards
            .get(&d.source.object.card)
            .ok_or("missing damage physical source")?;
        if d.id != DamageId(i as u32)
            || d.source.owner != physical.owner
            || d.controller.0 >= 4
            || d.source.controller.0 >= 4
            || d.source.default_controller.0 >= 4
            || d.source_handles.len() != 4
            || d.original_amount <= Quantity::zero()
            || d.amount.is_negative()
        {
            return Err("damage source identity/quantity invariant".into());
        }
        txn.validate_fact_identity(&d.source)?;
        if let Some(fact) = &d.source_appearance {
            txn.validate_source_appearance(d, fact)?;
        }
        // CR 712.15: the face the damage source had when its facts were
        // captured.
        let source_keywords = txn.copiable_values(d.source.view())?.keywords()?;
        let expected_keywords = &*source_keywords;
        let battlefield_creature = d.source.zone == Zone::Battlefield
            && d.source.characteristics.has_type(CardKind::Creature);
        // CR 113.10, 305.7: an admitted static or resolved effect can
        // remove printed keywords.
        let removable = d.source.zone == Zone::Battlefield
            && (txn.static_change_vocabulary().any(|c| {
                matches!(
                    c,
                    Change::RemoveAllAbilities { .. }
                        | Change::RemoveKeywords { .. }
                        | Change::ForbidKeywords { .. }
                        | Change::Subtypes {
                            op: ChangeOp::Set,
                            family: SubtypeFamily::Land,
                            ..
                        }
                )
            }) || txn
                .resolved_change_vocabulary()
                .any(|c| matches!(c, Change::RemoveAllAbilities { .. })));
        let keywords_valid = expected_keywords
                .iter()
                .all(|k| removable || d.source.keywords.contains(k))
                && d.source
                    .keywords
                    .iter()
                    .enumerate()
                    .all(|(index, keyword)| {
                        !d.source.keywords[..index].contains(keyword)
                            && (expected_keywords.contains(keyword)
                                || (d.source.zone == Zone::Battlefield
                                    && (txn.historical_granted_keyword(*keyword)
                                        // CR 122.1b: a keyword counter it had.
                                        || d.source.counters.iter().any(|stack| {
                                            stack.kind
                                                == mtg_contracts::kir::CounterKind::Keyword {
                                                    keyword: *keyword,
                                                }
                                        })
                                        // CR 702.109a: haste granted at entry.
                                        || (*keyword == KeywordAbility::Haste && d.source.entry_haste))))
                    });
        if !keywords_valid {
            return Err(
                "damage source keyword LKI outside admitted intrinsic/granted abilities".into(),
            );
        }
        if let Ok(current) = txn.current_source_facts(d.source.object)
            && !txn.prepared_damage_source_matches(d, current)
        {
            return Err("prepared damage source changed consumed facts".into());
        }
        // CR 510.1a: combat damage is dealt only by attacking and blocking creatures.
        if tx.kind == DamageKind::Combat
            && (!battlefield_creature || d.source.controller != d.controller)
        {
            return Err("invalid assigned combat source".into());
        }
    }
    let mut proposals = tx
        .entries
        .iter()
        .map(|d| (d.id, (d.original_amount.clone(), d.original_recipient)))
        .collect::<BTreeMap<_, _>>();
    let everyone_live = txn
        .state
        .rules
        .original_seating
        .iter()
        .all(|player| txn.is_live(*player));
    let mut used: BTreeMap<DamageId, Vec<EffectKey>> = BTreeMap::new();
    let mut shields: BTreeMap<EffectId, Quantity> = BTreeMap::new();
    for a in &tx.applications {
        let d = tx
            .entries
            .iter()
            .find(|d| d.id == a.damage)
            .ok_or("unknown application occurrence")?;
        let (before, recipient) = proposals
            .get_mut(&a.damage)
            .ok_or("missing application proposal")?;
        let uses = used.entry(a.damage).or_default();
        if *before != a.before || a.before <= Quantity::zero() || uses.contains(&a.effect) {
            return Err("repeated/out-of-order damage effect prefix".into());
        }
        let mut d = d.clone();
        d.recipient = *recipient;
        d.amount = before.clone();
        let mut redirected = None;
        if a.qualification
            .as_ref()
            .is_some_and(|q| q.quality.is_some())
            != matches!(a.effect, EffectKey::IntrinsicProtectionFromQuality { .. })
        {
            return Err("inconsistent damage protection qualification".into());
        }
        let (after, prevented) = match &a.effect {
            EffectKey::Delayed { .. } => return Err("non-damage effect in choice".into()),
            EffectKey::IntrinsicProtectionFromEverything { source } => {
                // CR 615, 702.16e, 702.16j: the protector's facts kept as the
                // damage was prevented, never the recipient as it is now (it
                // may have left). Protection from everything has no
                // damage-source test, so only the source's identity is read.
                //
                // "The kept keywords hold it" is "printed and not lost" only
                // because protection from everything is never granted,
                // removed or forbidden: no static grant (`statics.rs`
                // static keyword grants), static removal or ban
                // (`removable_keywords`), temporary grant
                // (`supported_temporary_keywords`) or resolved removal
                // executor admits it, and `current_keywords` starts empty
                // when printed abilities are lost. Admitting any of those
                // must revisit this check.
                let qualification = a
                    .qualification
                    .as_deref()
                    .ok_or("missing consumed protection-from-everything facts")?;
                let protector = &qualification.effect_source;
                txn.validate_fact_identity(protector)?;
                txn.validate_source_appearance(&d, &qualification.damage_source)?;
                if !kept_protector(txn, &d, *source, protector)
                    || !txn
                        .fact_definition(protector)?
                        .keywords
                        .contains(&KeywordAbility::ProtectionFromEverything)
                    || !protector
                        .keywords
                        .contains(&KeywordAbility::ProtectionFromEverything)
                {
                    return Err("invalid intrinsic prevention prefix".into());
                }
                (Quantity::zero(), a.before.clone())
            }
            EffectKey::IntrinsicProtectionFromQuality { source } => {
                let qualification = a
                    .qualification
                    .as_deref()
                    .ok_or("missing protection facts")?;
                let quality = qualification
                    .quality
                    .as_ref()
                    .ok_or("missing protection quality")?;
                let protector = &qualification.effect_source;
                txn.validate_fact_identity(protector)?;
                txn.validate_source_appearance(&d, &qualification.damage_source)?;
                // Like historical keyword grants, the game's vocabulary proves the
                // quality was possible, not that it was still held at that moment.
                if !kept_protector(txn, &d, *source, protector)
                    || !Pred::valid_protection(std::slice::from_ref(quality))
                    || quality.matches_characteristics(&qualification.damage_source.characteristics)
                        != Some(true)
                    || !(txn
                        .fact_definition(protector)?
                        .protection_qualities
                        .contains(quality)
                        || historical_grant(
                            txn,
                            |c| matches!(c, Change::QualityProtection { qualities } if qualities.contains(quality)),
                        ))
                {
                    return Err("invalid quality prevention prefix".into());
                }
                (Quantity::zero(), a.before.clone())
            }
            EffectKey::IntrinsicProtectionFromColor { source, color } => {
                let qualification = a
                    .qualification
                    .as_deref()
                    .ok_or("missing consumed fixed-color protection facts")?;
                let protector = &qualification.effect_source;
                txn.validate_fact_identity(protector)?;
                txn.validate_source_appearance(&d, &qualification.damage_source)?;
                // Replay proves the already-consumed recipient and damage-time
                // colors even when either object or its color provider left.
                if !kept_protector(txn, &d, *source, protector)
                    || !protector
                        .keywords
                        .iter()
                        .any(|k| k.fixed_protection_color() == Some(*color))
                    || !qualification
                        .damage_source
                        .characteristics
                        .colors
                        .contains(color)
                {
                    return Err("invalid fixed-color prevention prefix".into());
                }
                (Quantity::zero(), a.before.clone())
            }
            EffectKey::ShieldCounter { object } => {
                let qualification = a
                    .qualification
                    .as_deref()
                    .ok_or("missing consumed shield counter facts")?;
                let shielded = &qualification.effect_source;
                txn.validate_fact_identity(shielded)?;
                txn.validate_source_appearance(&d, &qualification.damage_source)?;
                if !kept_protector(txn, &d, *object, shielded)
                    || !shielded.counters.iter().any(|stack| {
                        stack.kind == mtg_contracts::kir::CounterKind::Shield
                            && stack.count > Quantity::zero()
                    })
                {
                    return Err("invalid shield counter prefix".into());
                }
                // CR 615.12: unpreventable damage passes through whole.
                if a.prevented == Quantity::zero() {
                    (a.before.clone(), Quantity::zero())
                } else {
                    (Quantity::zero(), a.before.clone())
                }
            }
            EffectKey::Resolved { id } => {
                if a.qualification.is_some() {
                    return Err(
                        "resolved damage effect cannot carry protection qualification".into(),
                    );
                }
                let e = txn
                    .state
                    .rules
                    .effects
                    .iter()
                    .find(|e| e.id == *id)
                    .ok_or("missing applied resolved effect")?;
                match &e.kind {
                    ResolvedEffectKind::Replacement {
                        replacement,
                        bound,
                        remaining,
                    } => {
                        let mtg_contracts::kir::ReplacedEvent::Damage(event) = &replacement.event
                        else {
                            return Err("applied effect wrong domain".into());
                        };
                        if !damage_rules::may_watch(event, bound, &d.recipient) {
                            return Err("resolved damage effect names another recipient".into());
                        }
                        if let EventChange::Redirect { to } = &replacement.change {
                            let to = damage_rules::bound_destination(to, bound)
                                .filter(|to| *to != d.recipient)
                                .ok_or("redirect prefix has no destination")?;
                            redirected = Some(to);
                            (a.before.clone(), Quantity::zero())
                        } else if unprevented(replacement, a) {
                            (a.before.clone(), Quantity::zero())
                        } else {
                            // CR 615.7: the shield's value before this
                            // transaction less what earlier members used.
                            let left = remaining.as_ref().map(|remaining| {
                                let mut left = remaining.clone();
                                left.subtract(&shields.get(id).cloned().unwrap_or_default());
                                left
                            });
                            let (after, prevented) = damage_rules::changed_amounts(
                                &replacement.change,
                                &a.before,
                                left,
                            )?
                            .ok_or("damage prefix applied a prevention of nothing")?;
                            shields.entry(*id).or_default().add(&prevented);
                            (after, prevented)
                        }
                    }

                    kind if kind.protects_player(&d.recipient) => {
                        (Quantity::zero(), a.before.clone())
                    }
                    _ => return Err("applied effect wrong domain".into()),
                }
            }
            EffectKey::StaticAbility { source, ability } => {
                // The consumed static source may since have departed;
                // its consumed facts bind the applied ability.
                let qualification = a
                    .qualification
                    .as_deref()
                    .ok_or("missing consumed static damage facts")?;
                let holder = &qualification.effect_source;
                txn.validate_fact_identity(holder)?;
                txn.validate_source_appearance(&d, &qualification.damage_source)?;
                if holder.object != *source || holder.zone != Zone::Battlefield {
                    return Err("invalid static damage prefix".into());
                }
                // CR 712.15: the face the holder had up when its
                // ability applied, even after it departed (CR 800.4a).
                let definition = txn.fact_definition(holder)?;
                let Some(StaticEffect::Rule {
                    rule: StaticRule::Replacement { replacement },
                    ..
                }) = definition
                    .static_abilities
                    .get(*ability as usize)
                    .map(|a| &a.effect)
                else {
                    return Err("static damage prefix names no rule".into());
                };
                if !matches!(
                    replacement.event,
                    mtg_contracts::kir::ReplacedEvent::Damage(_)
                ) {
                    return Err("static damage prefix names another event".into());
                }
                if let EventChange::Redirect { to } = &replacement.change {
                    let destination =
                        damage_rules::redirect_recipient(to, holder.object, holder.attached_to)
                            .ok_or("redirect prefix has no destination")?;
                    if destination == d.recipient {
                        return Err("redirect prefix leaves recipient unchanged".into());
                    }
                    // CR 800.4a can remove a participant or object mid-choice.
                    // Otherwise the current rule must authenticate the receipt,
                    // including when the claimed destination is not damageable.
                    if everyone_live
                        || (txn.recipient_chooser(&d.recipient)?.is_some()
                            && txn.recipient_chooser(&destination)?.is_some()
                            && txn.is_live(holder.controller))
                    {
                        let applied =
                            txn.static_damage_application(tx.kind, &d, *source, *ability)?;
                        if applied.and_then(|(_, _, to)| to) != Some(destination) {
                            return Err(
                                "redirect prefix destination differs from static rule".into()
                            );
                        }
                    }
                    redirected = Some(destination);
                    (a.before.clone(), Quantity::zero())
                } else if unprevented(replacement, a) {
                    (a.before.clone(), Quantity::zero())
                } else {
                    damage_rules::changed_amounts(&replacement.change, &a.before, None)?
                        .ok_or("damage prefix applied a prevention of nothing")?
                }
            }
        };
        if a.after != after || a.prevented != prevented || a.recipient_after != redirected {
            return Err("invalid transformed damage prefix".into());
        }
        *before = after;
        if let Some(redirected) = redirected {
            *recipient = redirected;
        }
        uses.push(a.effect);
    }
    for d in &tx.entries {
        if !proposals
            .get(&d.id)
            .is_some_and(|(amount, recipient)| *amount == d.amount && *recipient == d.recipient)
            || used.get(&d.id).cloned().unwrap_or_default() != d.applied
        {
            return Err("damage ledger/prefix mismatch".into());
        }
    }

    Ok(())
}

/// CR 615.12: a prevention that applied only for what else it does.
fn unprevented(replacement: &mtg_contracts::kir::Replacement, a: &DamageApplication) -> bool {
    a.prevented == Quantity::zero()
        && replacement.then.is_some()
        && matches!(replacement.change, EventChange::Prevent { .. })
}
