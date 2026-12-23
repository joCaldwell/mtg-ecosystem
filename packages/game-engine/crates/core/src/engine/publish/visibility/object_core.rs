//! Viewer-independent object projection core and ability source metadata.
use super::*;
use crate::query::production::{mana_text, may_change_itself};

pub(super) type ObjectCores = std::cell::RefCell<Arc<BTreeMap<ObjectId, Arc<ObjectCore>>>>;
#[derive(Clone, PartialEq, Eq)]
pub(super) struct GrantedRow {
    pub(super) kind: mtg_view::GrantedAbilityKind,
    pub(super) text: Option<String>,
    pub(super) grantor_oracle_id: Option<String>,
    pub(super) grantor_face: mtg_view::ViewCardFace,
    pub(super) mana_reads_pt: bool,
    pub(super) mana_tap_trigger: bool,
}

#[derive(Clone)]
pub(super) struct ObjectCore {
    pub(super) faces: Option<VisibleFaces>,
    pub(super) face_down_abilities: Vec<mtg_view::VisibleAbilityLine>,
    pub(super) keywords: Vec<mtg_view::VisibleKeyword>,
    pub(super) protection_qualities: Vec<String>,
    pub(super) keyword_changes: Option<mtg_view::VisibleKeywordChanges>,
    pub(super) printed_abilities_lost: bool,
    pub(super) basic_land_types_set: bool,
    pub(super) granted: Vec<(ability_layers::GrantKey, GrantedRow)>,
    pub(super) statics: Vec<mtg_view::VisibleStatic>,
    pub(super) restrictions: Vec<mtg_view::VisibleCreatureRestriction>,
    pub(super) activation_ban: Option<mtg_view::VisibleActivationBan>,
    pub(super) token: Option<VisibleToken>,
    pub(super) mana_text: Option<mtg_view::ManaText>,
    pub(super) copied_oracle_id: Option<String>,
    pub(super) copy_exceptions: Option<mtg_view::VisibleCopyExceptions>,
    pub(super) gained: Vec<mtg_view::VisibleGainedAbility>,
    pub(super) mana_ability_used: Option<bool>,
    pub(super) used_abilities: Vec<mtg_view::VisibleUsedAbility>,
    pub(super) characteristics: mtg_view::VisibleCharacteristics,
    pub(super) names: Vec<String>,
    pub(super) designations: mtg_view::ObjectDesignations,
}

impl RulesTxn {
    #[inline]
    pub(in crate::engine) fn visible_ability_oracle_id(
        &self,
        object: ObjectId,
    ) -> Result<&str, String> {
        visible_ability_oracle_id(self, object)
    }

    /// CR 113.7a, 608.2h: the card an ability's source is named as: once it
    /// has left, the one whose values `kept` last saw it with, not the card
    /// it was a copy on; empty for a token no card made.
    #[inline]
    pub(in crate::engine) fn kept_ability_oracle_id(
        &self,
        object: ObjectId,
        kept: Option<&ObjectBefore>,
    ) -> Result<String, String> {
        kept_ability_oracle_id(self, object, kept)
    }

    /// CR 111.4: the name of a token source whose published `oracle_id` is
    /// empty, read from its effective definition or, once it has left, from
    /// the last-known facts its ability kept (CR 113.7a, 608.2h). Publish it
    /// only beside that id, to the same viewers.
    #[inline]
    pub(in crate::engine) fn visible_ability_source_name(
        &self,
        oracle_id: &str,
        object: ObjectId,
        kept: Option<&ObjectBefore>,
    ) -> Result<Option<&str>, String> {
        visible_ability_source_name(self, oracle_id, object, kept)
    }

    #[inline]
    pub(in crate::engine) fn visible_faces(
        &self,
        object: &Object,
    ) -> Result<Option<VisibleFaces>, String> {
        visible_faces(self, object)
    }

    /// CR 707.2, 707.3, 613.2a: the printed card a copy's values came from:
    /// what a copy effect it has now reads, or a token or spell copy's saved
    /// card. A merged permanent shows its topmost component (CR 731.2a).
    #[inline]
    pub(in crate::engine) fn object_copied_oracle_id(
        &self,
        object: &Object,
    ) -> Result<Option<String>, String> {
        object_copied_oracle_id(self, object)
    }

    // Rows of a visible object that no viewer's handles enter, in the
    // projection's evaluation order. Rules-only: publication changes player
    // knowledge between viewers, never an input of these derivations.
    #[inline]
    pub(super) fn object_core(
        &self,
        object: &Object,
        index: Option<&ProjectionIndex>,
    ) -> Result<ObjectCore, String> {
        object_core(self, object, index)
    }
}

fn object_copied_oracle_id(txn: &RulesTxn, object: &Object) -> Result<Option<String>, String> {
    let top = object.top().card;
    let token = txn.state.rules.tokens.get(&top);
    if txn.effective_copy(object).is_none() {
        return Ok(token.and_then(|copy| copy.spec.copied_oracle_id().map(str::to_owned)));
    }
    let values = txn.copiable_values(CopiableView::Live(object.id))?;
    if !object.merged.is_empty() && token.is_none() && values.card == Some(top) {
        return Ok(None);
    }
    txn.copied_oracle_id(&values)
}

/// The printed card `object` shows. CR 707.2, 111.13: a copy of a spell is
/// not a token until it becomes a permanent, so while `token` is unpublished
/// its row names the printed card whose values it has; none for a copy of a
/// face-down spell (CR 708.2). Where `token` is published it alone names the
/// copied card, and a token's own made-up id is never published.
pub(super) fn shown_oracle_id<'t>(txn: &'t RulesTxn, object: &Object) -> Result<&'t str, String> {
    let rules = &txn.state.rules;
    let card = object.top().card;
    Ok(match rules.tokens.get(&card) {
        None => {
            let card = rules.cards.get(&card).ok_or("missing object definition")?;
            &card.oracle_id
        }
        Some(copy) if !copy.is_token(object) => copy.spec.copied_oracle_id().unwrap_or_default(),
        Some(_) => "",
    })
}

/// CR 731.2, 708.5: the components `viewer` may name.
pub(super) fn visible_components(
    txn: &RulesTxn,
    viewer: PlayerId,
    object: &Object,
) -> Result<Vec<mtg_view::VisibleComponent>, String> {
    if object.merged.is_empty() {
        return Ok(vec![]);
    }
    let face_down = object.face_down_component();
    let copy = txn.effective_copy(object);
    let host = (object.id.card, object.face());
    // CR 613.2a: a later copy effect leaves no component its own values.
    let values = CopiedValues::components(copy, host, object.merged.len() - 1);
    let text = |id: &ObjectId| {
        let (cards, entered) = values.as_ref()?;
        let &(card, face) = cards.iter().find(|(card, _)| *card == id.card)?;
        let key = match entered {
            Some(CopiedValues::Card { key, .. }) if card == host.0 => *key,
            Some(_) if card == host.0 => return None,
            _ => copiable_identity::ValuesKey::printed(card, face),
        };
        let labels = txn.face_definition(key).ok()?.source_labels.as_ref()?;
        (!labels.text.is_empty()).then(|| labels.text.clone())
    };
    let row = |id: &ObjectId| {
        let face_down = face_down == Some(*id);
        let named = !face_down || txn.component_visible(viewer, object);
        let rules = &txn.state.rules;
        let card = rules.cards.get(&id.card).ok_or("missing component")?;
        let token = rules.tokens.get(&id.card);
        Ok(mtg_view::VisibleComponent {
            oracle_id: match token {
                None if named => card.oracle_id.clone(),
                _ => String::new(),
            },
            name: match token {
                _ if !named => None,
                Some(token) => Some(token.generated_definition()?.name.clone()),
                None => Some(txn.physical_definition(id.card)?.name.clone()),
            },
            // CR 708.2: a face-down permanent has no component's text.
            text: text(id).filter(|_| !face_down && object.face_down.is_none()),
            face_down,
        })
    };
    object.merged.iter().map(row).collect()
}

fn visible_ability_oracle_id(txn: &RulesTxn, object: ObjectId) -> Result<&str, String> {
    // CR 708.2a, 708.5: a present source shows its copiable values, so a
    // face-down one names no card and its card is not read. A source that
    // has left names its card, whichever face it had: CR 708.9 revealed a
    // face-down permanent as it left, and a face-down spell, which has no
    // abilities (CR 708.2), is never an ability's source.
    let effective = if txn.current(object).is_ok() {
        txn.copiable_definition(object)?
    } else {
        // CAP-73 1b: reads the kept key the caller's saved ability holds.
        txn.physical_definition(object.card)?
    };
    if !effective.oracle_id.starts_with("token:") {
        return Ok(&effective.oracle_id);
    }
    // CR 707.2, 707.10a: a copy, on the stack, on the battlefield or ceased
    // to exist, names the card its values came from as it was made; a
    // face-down one, or a copy of a face-down original, names none (CR 708.2).
    let shown = txn.current(object).map_or(object, Object::top);
    let copied = match txn.state.rules.tokens.get(&shown.card) {
        _ if txn.is_face_down(object) => None,
        token => token.and_then(|token| token.spec.copied_oracle_id()),
    };
    if let Some(copied) = copied {
        return Ok(copied);
    }
    let original = txn.physical_definition(shown.card)?;
    Ok(if original.oracle_id.starts_with("token:") {
        ""
    } else {
        &original.oracle_id
    })
}
fn kept_ability_oracle_id(
    txn: &RulesTxn,
    object: ObjectId,
    kept: Option<&ObjectBefore>,
) -> Result<String, String> {
    if let Some(facts) = kept.filter(|_| txn.current(object).is_err()) {
        let values = txn.copiable_values(facts.view())?;
        // CR 708.9: one that was face down is named as it was revealed, and a
        // copy of a face-down permanent, whose values name no card, as itself.
        if values.card.is_some() {
            return Ok(txn.copied_oracle_id(&values)?.unwrap_or_default());
        }
    }
    visible_ability_oracle_id(txn, object).map(str::to_owned)
}
fn visible_ability_source_name<'txn>(
    txn: &'txn RulesTxn,
    oracle_id: &str,
    object: ObjectId,
    kept: Option<&ObjectBefore>,
) -> Result<Option<&'txn str>, String> {
    if !oracle_id.is_empty() {
        return Ok(None);
    }
    // CR 708.2: face-down values are no token's, live or last known, so a
    // face-down token names nothing here.
    let effective = match kept {
        _ if txn.current(object).is_ok() => txn.copiable_definition(object)?,
        Some(facts) => txn.fact_definition(facts)?,
        None => return Ok(None),
    };
    let token = effective.oracle_id.starts_with("token:") && !effective.name.is_empty();
    Ok(token.then_some(effective.name.as_str()))
}

pub(super) fn cached_object_core(
    txn: &RulesTxn,
    object: &Object,
    index: Option<&ProjectionIndex>,
    cores: Option<&ObjectCores>,
) -> Result<Arc<ObjectCore>, String> {
    match cores {
        Some(cores) => {
            let mut cores = cores.borrow_mut();
            if let Some(core) = cores.get(&object.id) {
                Ok(Arc::clone(core))
            } else {
                let core = Arc::new(txn.object_core(object, index)?);
                Arc::make_mut(&mut cores).insert(object.id, Arc::clone(&core));
                Ok(core)
            }
        }
        None => Ok(Arc::new(txn.object_core(object, index)?)),
    }
}

pub(super) fn visible_exile_permission(
    object: &Object,
) -> Option<mtg_view::VisibleExilePermission> {
    object
        .exile_permission
        .map(|grant| mtg_view::VisibleExilePermission {
            player: grant.player,
            designation: grant.designation.into(),
            after_turn: grant.after_turn,
        })
}
fn visible_faces(txn: &RulesTxn, object: &Object) -> Result<Option<VisibleFaces>, String> {
    // CR 707.8: an entry copy has one face, which `names` and
    // `copied_oracle_id` identify; the physical card's faces stay its own.
    let definition = txn.physical_definition(object.top().card)?;
    Ok(definition.back_face.as_ref().map(|back| VisibleFaces {
        layout: definition.layout.into(),
        front_name: definition.name.clone(),
        back_name: back.name.clone(),
        active_face: (definition.layout != FaceLayout::Split || object.zone == Zone::Stack)
            .then(|| object.face().into()),
    }))
}
/// CR 613.1f, 707.2: `left`'s keywords absent from `right`, by name. Of a
/// keyword whose instances add up, each one more than `right` has.
fn keyword_difference(left: &[Keyword], right: &[Keyword]) -> Vec<mtg_view::VisibleKeyword> {
    let mut rest: Vec<&Keyword> = right.iter().collect();
    let mut difference: Vec<&Keyword> = vec![];
    for keyword in left {
        match rest.iter().position(|k| *k == keyword) {
            Some(held) if keyword.name.facts().adds_up => drop(rest.swap_remove(held)),
            Some(_) => {}
            None if keyword.joins(difference.iter().copied()) => difference.push(keyword),
            None => {}
        }
    }
    difference.sort_by_key(|k| k.name);
    difference
        .into_iter()
        .filter_map(mtg_view::VisibleKeyword::shown)
        .collect()
}

/// CR 702.16a, 613.1f, 707.2: `left`'s qualities absent from `right`, in
/// `left`'s order.
fn quality_difference(left: &[Pred], right: &[Pred]) -> Vec<Pred> {
    let mut difference: Vec<Pred> = vec![];
    for quality in left {
        if !right.contains(quality) && !difference.contains(quality) {
            difference.push(quality.clone());
        }
    }
    difference
}

fn object_core(
    txn: &RulesTxn,
    object: &Object,
    index: Option<&ProjectionIndex>,
) -> Result<ObjectCore, String> {
    let static_sources = index.map(|index| index.static_sources.as_slice());
    let definition = txn.copiable_definition(object.id)?;
    // CR 702.26b, 708.2, 613.1f: the same active printed text feeds
    // static rows and the predefined-token proof for every viewer.
    let face_up = object.present_on_battlefield() && object.face_down.is_none();
    let printed_abilities_lost =
        face_up && txn.printed_abilities_lost_with_sources(object.id, static_sources)?;
    let basic_land_types_set = face_up
        && txn.land_type_setters(static_sources)
        && txn.type_layer(object.id)?.rules_text_removed;
    let printed_active = face_up && !printed_abilities_lost;
    // CR 707.2, 707.3, 613.2a: the printed card a copy's values came from:
    // what a copy effect it has now reads, or a token or spell copy's saved
    // card.
    let copied_oracle_id = txn.object_copied_oracle_id(object)?;
    // CR 707.9: a copy effect's exceptions, or a token copy's inherited
    // and own ones.
    let copy_exceptions = match txn.effective_copy(object) {
        Some(copy) => copy.shown_changes(),
        None => match txn.state.rules.tokens.get(&object.id.card) {
            Some(token) => tokens::token_copy_exceptions(txn, object.id.card, token)?,
            None => vec![],
        },
    };
    let token = if let Some(token) = txn
        .state
        .rules
        .tokens
        .get(&object.top().card)
        .filter(|t| t.is_token(object))
    {
        // CR 111.3, 701.36a, 707.2: populate copies the recipe's text.
        // A copied printing is read through its catalog identity instead.
        let recipe = copied_oracle_id.is_none();
        Some(VisibleToken {
            name: token.generated_definition()?.name.clone(),
            keywords: token
                .generated_definition()?
                .keywords
                .iter()
                .filter_map(mtg_view::VisibleKeyword::shown)
                .collect(),
            predefined: if printed_active
                && recipe
                && !(definition.mana_abilities.is_empty() && definition.activated.is_empty())
                && copy_exceptions.is_empty()
            {
                mtg_contracts::PredefinedToken::of_definition(definition)
            } else {
                None
            },
            // CR 708.2: a face-down token shows no printing.
            creator_oracle_id: if object.face_down.is_some() {
                None
            } else {
                txn.token_creator_oracle_id(token)?
            },
        })
    } else {
        None
    };
    // CR 731.2a: a merged permanent, or a copy of one, has text that no card
    // it names gives whole.
    let merged = face_up
        && (!object.merged.is_empty() || copiable_identity::has_merged_values(txn, object)?);
    let recipe = token.is_some() && copied_oracle_id.is_none();
    // A copy that names no card looks like a recipe token, whose proof lets a
    // reader take its own statics as settled.
    let unnamed_copy = merged && recipe && object.merged.is_empty();
    let mana_text = (face_up && (recipe || merged)).then(|| {
        let mut statics = definition.static_abilities.iter();
        if unnamed_copy && statics.any(|ability| may_change_itself(&ability.effect)) {
            mtg_view::ManaText::Unproved
        } else {
            mana_text(definition, merged)
        }
    });
    let copy_exceptions = mtg_view::VisibleCopyExceptions::from_kir(&copy_exceptions);
    // CR 708.2a, 707.9a: both reads use the face-down values or the
    // copied face with its exceptions, even for a viewer who knows the card.
    let (keywords, protection_qualities, keyword_changes) = if object.zone == Zone::Battlefield {
        let held = attachments::current_abilities::<Keyword>(txn, object.id, static_sources)?;
        let current = held.keywords;
        let copiable = txn.copiable_keywords(object.id)?;
        // CR 702.16a, 708.2: a face-down permanent shows no quality.
        let qualities = if object.face_down.is_some() {
            vec![]
        } else {
            held.qualities
        };
        let printed: &[_] = match object.face_down {
            Some(_) => &[],
            None => &txn.copiable_definition(object.id)?.protection_qualities,
        };
        let fmt_q = |qs: &[Pred]| -> Vec<String> {
            qs.iter()
                .map(|q| effects::display::quality_phrase(q).unwrap_or_default())
                .collect()
        };
        let changes = mtg_view::VisibleKeywordChanges {
            gained: keyword_difference(&current, &copiable),
            lost: keyword_difference(&copiable, &current),
            gained_qualities: fmt_q(&quality_difference(&qualities, printed)),
            lost_qualities: fmt_q(&quality_difference(printed, &qualities)),
        };
        let changed = !(changes.gained.is_empty()
            && changes.lost.is_empty()
            && changes.gained_qualities.is_empty()
            && changes.lost_qualities.is_empty());
        (
            (current.iter())
                .filter_map(mtg_view::VisibleKeyword::shown)
                .collect(),
            fmt_q(&qualities),
            changed.then_some(changes),
        )
    } else {
        (vec![], vec![], None)
    };
    // CR 613.1f, 708.2: use the same ordered, ability-loss filtered
    // identities as target collection, even on a face-up copy.
    let face_down_abilities = if (object.zone == Zone::Battlefield || object.zone == Zone::Stack)
        && FaceDown::gives_abilities(txn, object)?
    {
        txn.object_triggered_abilities(object.id)?
            .into_iter()
            .filter(|held| matches!(held.ability, EffectiveTriggerAbility::FaceDown { .. }))
            .map(|_| mtg_view::VisibleAbilityLine(face_down::WARD_LABEL.to_owned()))
            .collect()
    } else {
        vec![]
    };
    Ok(ObjectCore {
        face_down_abilities,
        copy_exceptions,
        names: txn
            .object_names(object)?
            .into_iter()
            .map(str::to_owned)
            .collect(),
        faces: txn.visible_faces(object)?,
        keywords,
        protection_qualities,
        keyword_changes,
        printed_abilities_lost,
        basic_land_types_set,
        restrictions: if object.present_on_battlefield() {
            let current = txn.creature_restrictions(object.id, static_sources)?;
            [
                CreatureRestriction::CantAttack,
                CreatureRestriction::CantBeBlocked,
                CreatureRestriction::CantAttackOrBlock,
                CreatureRestriction::CantBlock,
            ]
            .into_iter()
            .filter(|r| current.contains(r))
            .map(mtg_view::VisibleCreatureRestriction::from_kir)
            .collect()
        } else {
            vec![]
        },
        // CR 602.5, 109.2: battlefield permanents only; the reader returns
        // none elsewhere.
        activation_ban: txn
            .activation_ban_with_sources(object.id, static_sources)?
            .map(Into::into),
        token,
        mana_text,
        copied_oracle_id,
        // CR 707.9a: abilities copy exceptions added, by their printed card.
        gained: txn
            .gained_abilities(object)
            .iter()
            .map(|ability| ability.visible(txn))
            .collect::<Result<_, String>>()?,
        granted: txn
            .granted_abilities(object.id, static_sources)?
            .into_iter()
            .filter_map(|(grant, ability)| {
                Some((grant, effects::display::granted_ability_meta(ability)?))
            })
            .map(|(grant, (kind, mana_reads_pt, mana_tap_trigger))| {
                let own = ability_layers::grant_source(txn, grant) == Some(object.id);
                let (grantor_oracle_id, grantor_face) = match grant {
                    GrantedAbilityId::Static { grantor, .. } => {
                        let oracle = txn
                            .visible_ability_oracle_id(grantor)
                            .ok()
                            .filter(|s| !s.is_empty())
                            .map(str::to_owned);
                        let face = txn
                            .copiable_values(CopiableView::Live(grantor))
                            .and_then(|v| v.key())
                            .map(|k| mtg_view::ViewCardFace::from(k.face()))
                            .unwrap_or_default();
                        (oracle, face)
                    }
                    // CR 607.2a: printed on the front face of the card it is
                    // borrowed from.
                    GrantedAbilityId::Borrowed { member, .. } => (
                        txn.key_oracle_id(copiable_identity::ValuesKey::of_card(member))
                            .ok()
                            .flatten(),
                        mtg_view::ViewCardFace::Front,
                    ),
                    GrantedAbilityId::Effect { effect, .. } => match effect {
                        EffectKey::Resolved { id } => txn
                            .effect_row(id)
                            .map(|(e, _)| {
                                let oracle = txn
                                    .key_oracle_id(e.origin.source_key)
                                    .ok()
                                    .flatten()
                                    .or_else(|| {
                                        txn.visible_ability_oracle_id(e.origin.source)
                                            .ok()
                                            .filter(|s| !s.is_empty())
                                            .map(str::to_owned)
                                    });
                                let face = mtg_view::ViewCardFace::from(e.origin.face_key().face());
                                (oracle, face)
                            })
                            .unwrap_or((None, mtg_view::ViewCardFace::Front)),
                        _ => (None, mtg_view::ViewCardFace::Front),
                    },
                };
                (
                    grant,
                    GrantedRow {
                        kind,
                        text: txn.granted_line(grant, None, own),
                        grantor_oracle_id,
                        grantor_face,
                        mana_reads_pt,
                        mana_tap_trigger,
                    },
                )
            })
            .collect(),
        statics: if printed_active {
            static_rows::project(txn, object, definition)?
        } else {
            vec![]
        },
        used_abilities: used_abilities(txn, object.id)?,
        mana_ability_used: definition
            .mana_abilities
            .first()
            .and_then(|a| a.limit.map(|_| txn.mana_ability_used(object.id))),
        characteristics: txn
            .characteristics_with_sources(object.id, static_sources)?
            .into(),
        designations: txn.object_designations_with_sources(object, static_sources)?,
    })
}

/// CR 602.5b: the object's limited abilities that can't be activated again,
/// this turn or for as long as it is this object.
fn used_abilities(
    txn: &RulesTxn,
    object: ObjectId,
) -> Result<Vec<mtg_view::VisibleUsedAbility>, String> {
    use mtg_view::{UsedAbility, VisibleUsedAbility};
    let rules = &txn.state.rules;
    let mut used = vec![];
    let mut push = |ability, limit, key, block: fn(&mtg_contracts::SourceLabels) -> &[u32], at| {
        let labels = txn.face_definition(key)?.source_labels.as_ref();
        used.push(VisibleUsedAbility {
            ability,
            once: limit == Limit::Once {},
            text: labels.and_then(|labels| {
                let block = *block(labels).get(at as usize)?;
                decision_context::block_line(labels, None, block).map(str::to_owned)
            }),
        });
        Ok::<_, String>(())
    };
    if (rules.activation_uses.iter()).any(|k| k.source == object) {
        let printed = txn.copiable_definition(object)?.activated.len();
        let gained = txn.gained_abilities(txn.current(object)?).len();
        let printed = (0..printed as u32).map(|index| UsedAbility::Activated { index });
        for ability in printed.chain((0..gained as u32).map(|index| UsedAbility::Gained { index }))
        {
            let named = match ability {
                UsedAbility::Gained { index } => ActivatedAbilityIdentity::Gained { index },
                UsedAbility::Activated { index } | UsedAbility::Mana { index } => {
                    ActivatedAbilityIdentity::Printed { index }
                }
            };
            let (key, origin) = txn.activated_origin(object, named)?;
            if let Some(at) = origin.printed_index()
                && let Some(limit) = txn.activation_limit(key, at)?
                && txn.activation_use_count(object, key, at) >= limit.uses()
            {
                push(ability, limit, key, |labels| &labels.activated, at)?;
            }
        }
    }
    if (rules.mana_ability_uses.iter()).any(|k| k.source == object) {
        for index in 0..txn.copiable_definition(object)?.mana_abilities.len() as u32 {
            let key = txn.mana_use_key(object, mana_permanents::ManaSlot::Printed(index))?;
            if let Some(limit) = (txn.mana_limit(&key))
                .filter(|_| txn.mana_slot_used(object, mana_permanents::ManaSlot::Printed(index)))
            {
                let ability = UsedAbility::Mana { index };
                push(ability, limit, key.key, |labels| &labels.mana, key.index)?;
            }
        }
    }
    Ok(used)
}
