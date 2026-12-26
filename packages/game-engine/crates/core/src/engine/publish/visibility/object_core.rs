//! Viewer-independent object projection core and ability source metadata.
use super::*;
use crate::query::production::{mana_text, may_change_itself};

pub(super) type ObjectCores = std::cell::RefCell<Arc<BTreeMap<ObjectId, Arc<ObjectCore>>>>;
#[derive(Clone, PartialEq, Eq)]
pub(super) struct GrantedRow {
    pub(super) limited: Option<(bool, bool)>,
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
    pub(super) statics: Vec<static_rows::StaticRow>,
    pub(super) restrictions: Vec<mtg_view::VisibleCreatureRestriction>,
    pub(super) activation_bans: Vec<mtg_view::VisibleActivationBan>,
    pub(super) token: Option<VisibleToken>,
    pub(super) mana_text: Option<mtg_view::ManaText>,
    pub(super) copied_oracle_id: Option<String>,
    pub(super) copy_exceptions: Option<mtg_view::VisibleCopyExceptions>,
    pub(super) gained: Vec<mtg_view::VisibleGainedAbility>,
    pub(super) mana_ability_used: Option<bool>,
    pub(super) limited_abilities: Vec<mtg_view::VisibleLimitedAbility>,
    pub(super) characteristics: mtg_view::VisibleCharacteristics,
    pub(super) names: Vec<String>,
    pub(super) marks: Marks,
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

    #[inline]
    pub(in crate::engine) fn printed_rows(
        &self,
        seen: &stored_history::CommittedObservation,
    ) -> Vec<(ObjectHandle, CardId)> {
        printed_rows(self, seen)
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

/// Reads the rows themselves, so a row this viewer is not shown the identity
/// of gives no card.
fn printed_rows(
    txn: &RulesTxn,
    seen: &stored_history::CommittedObservation,
) -> Vec<(ObjectHandle, CardId)> {
    let handles = &txn.state.knowledge.visibility[usize::from(seen.view.viewer.0)].handles;
    let named = seen.view.objects.iter().filter(|row| {
        !row.oracle_id.is_empty() && row.copied_oracle_id.is_none() && row.token.is_none()
    });
    named
        .filter_map(|row| {
            let handle = ObjectHandle::from(&row.handle);
            let object = txn.current_opt(*handles.get(&handle.0)?)?;
            let card = object.top().card;
            shows_own_printing(txn, object).then_some((handle, card))
        })
        .collect()
}

/// CR 707.2, 731.2a: whether `object`'s values are its top card's own.
fn shows_own_printing(txn: &RulesTxn, object: &Object) -> bool {
    let top = object.top().card;
    if txn.state.rules.tokens.contains_key(&top) {
        return false;
    }
    txn.effective_copy(object).is_none()
        || !object.merged.is_empty()
            && txn
                .copiable_values(CopiableView::Live(object.id))
                .is_ok_and(|values| values.card == Some(top))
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
        let face_down = object.hides(*id);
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

/// CR 708.2, 708.5: a face-down token says only that it is one to a player
/// who may not look at it.
pub(super) fn shown_token(
    object: &Object,
    token: Option<VisibleToken>,
    identified: bool,
) -> Option<VisibleToken> {
    token.map(|token| match object.face_down {
        Some(_) if !identified => VisibleToken {
            name: String::new(),
            keywords: vec![],
            predefined: None,
            creator_oracle_id: None,
        },
        _ => token,
    })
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
    let mut mana_text = (face_up && (recipe || merged)).then(|| {
        let mut statics = definition.static_abilities.iter();
        if unnamed_copy && statics.any(|ability| may_change_itself(&ability.effect)) {
            mtg_view::ManaText::Unproved
        } else {
            mana_text(definition, merged)
        }
    });
    // CR 111.3: a reader finds such a text on the card.
    if mana_text == Some(mtg_view::ManaText::Unproved)
        && let Some(creator) = token.as_ref().and_then(|t| t.creator_oracle_id.as_deref())
        && let Some(card) = txn.prepared.catalog.definition_by_oracle_id(creator)
        && (card.token_recipes().iter()).any(|recipe| recipe.abilities.matches(definition))
    {
        mana_text = None;
    }
    let written = (copy_exceptions.iter())
        .filter(|_| txn.effective_copy(object).is_none())
        .filter_map(|change| Some(change.ability()?.1.to_owned()))
        .collect();
    let mut copy_exceptions = mtg_view::VisibleCopyExceptions::from_kir(&copy_exceptions);
    if let Some(exceptions) = &mut copy_exceptions {
        exceptions.added_abilities = written;
    }
    if let Some(exceptions) = &mut copy_exceptions
        && (exceptions.name.as_ref()).is_some_and(|name| *name != definition.name)
    {
        exceptions.copied_name = Some(definition.name.clone());
    }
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
        // CR 702.16k: the permanent shows whom it keeps.
        let from_player = (!held.players.is_empty() && object.face_down.is_none())
            .then(|| "the chosen player".to_owned());
        let printed: &[_] = match object.face_down {
            Some(_) => &[],
            None => &txn.copiable_definition(object.id)?.protection_qualities,
        };
        let fmt_q = |qs: &[Pred]| -> Vec<String> {
            qs.iter()
                .map(|q| mtg_contracts::kir::nouns::quality(q).unwrap_or_default())
                .collect()
        };
        let changes = mtg_view::VisibleKeywordChanges {
            gained: keyword_difference(&current, &copiable),
            lost: keyword_difference(&copiable, &current),
            gained_qualities: (fmt_q(&quality_difference(&qualities, printed)).into_iter())
                .chain(from_player.clone())
                .collect(),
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
            fmt_q(&qualities).into_iter().chain(from_player).collect(),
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
        activation_bans: txn.visible_activation_bans(object.id, static_sources)?,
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
                let limit = match ability {
                    ability_layers::GrantedRef::Activated(a) => a.limit(),
                    ability_layers::GrantedRef::Mana(a) => a.limit,
                    _ => None,
                };
                Some((
                    grant,
                    limit,
                    effects::display::granted_ability_meta(ability)?,
                ))
            })
            .map(|(grant, limit, (kind, mana_reads_pt, mana_tap_trigger))| {
                let limited = if let Some(limit) = limit
                    && object.present_on_battlefield()
                {
                    let first = txn.first_granted_use(object.id, grant)?;
                    visible_limit(txn, first, limit)
                } else {
                    None
                };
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
                    GrantedAbilityId::Borrowed { .. } => ability_layers::grant_origin(txn, grant)
                        .map(|(key, _)| {
                            (
                                txn.key_oracle_id(key).ok().flatten(),
                                mtg_view::ViewCardFace::from(key.face()),
                            )
                        })
                        .unwrap_or((None, mtg_view::ViewCardFace::Front)),
                    GrantedAbilityId::Effect { effect, .. } => match effect {
                        GrantEffect::Resolved { id } => txn
                            .effect_row(id)
                            .and_then(|(e, _)| {
                                let oracle = txn
                                    .key_oracle_id(e.origin.source_key.face()?)
                                    .ok()
                                    .flatten()
                                    .or_else(|| {
                                        txn.visible_ability_oracle_id(e.origin.source?)
                                            .ok()
                                            .filter(|s| !s.is_empty())
                                            .map(str::to_owned)
                                    });
                                let face =
                                    mtg_view::ViewCardFace::from(e.origin.face_key()?.face());
                                Some((oracle, face))
                            })
                            .unwrap_or((None, mtg_view::ViewCardFace::Front)),
                        GrantEffect::Emblem { .. } => ability_layers::grant_origin(txn, grant)
                            .map(|(key, _)| {
                                (
                                    txn.key_oracle_id(key).ok().flatten(),
                                    mtg_view::ViewCardFace::from(key.face()),
                                )
                            })
                            .unwrap_or((None, mtg_view::ViewCardFace::Front)),
                    },
                };
                Ok::<_, String>((
                    grant,
                    GrantedRow {
                        limited,
                        kind,
                        text: txn.granted_line(grant, None, own),
                        grantor_oracle_id,
                        grantor_face,
                        mana_reads_pt,
                        mana_tap_trigger,
                    },
                ))
            })
            .collect::<Result<_, _>>()?,
        statics: if printed_active {
            static_rows::project(txn, object, definition)?
        } else {
            vec![]
        },
        limited_abilities: if printed_active && object.zone == Zone::Battlefield {
            limited_abilities(txn, object, definition)?
        } else {
            vec![]
        },
        mana_ability_used: definition
            .mana_abilities
            .first()
            .and_then(|a| a.limit.map(|_| txn.mana_ability_used(object.id))),
        characteristics: txn
            .characteristics_with_sources(object.id, static_sources)?
            .into(),
        marks: marks::effective(txn, object, static_sources)?,
    })
}

/// CR 602.5b, 702.177a: show permanent limits and spent turn limits.
fn visible_limit(
    txn: &RulesTxn,
    first: stack_costs::ActivationUse,
    limit: Limit,
) -> Option<(bool, bool)> {
    let used = txn.activation_use_count(first) >= limit.uses();
    let once = limit == Limit::Once {};
    (once || used).then_some((once, used))
}

/// CR 602.5b: the object's abilities that can be used only once while it is
/// this object, used or not, and those it can't use again this turn; and
/// CR 607.2d: its modes that can be chosen only once, by the same rule. The
/// caller has made sure that the object has its printed abilities.
fn limited_abilities(
    txn: &RulesTxn,
    object: &Object,
    definition: &Definition,
) -> Result<Vec<mtg_view::VisibleLimitedAbility>, String> {
    use mtg_view::{LimitedAbilityId as Id, VisibleLimitedAbility};
    let gained = txn.gained_abilities(object);
    let activated = (0..)
        .zip(&definition.activated)
        .filter(|(_, a)| a.limit().is_some())
        .map(|(index, _)| Id::Activated { index });
    let copied = (0..gained.len() as u32).map(|index| Id::Gained { index });
    let mana = (0..)
        .zip(&definition.mana_abilities)
        .filter(|(_, a)| a.limit.is_some())
        .map(|(index, _)| Id::Mana { index });
    let mut rows = vec![];
    for ability in activated.chain(copied).chain(mana) {
        let first = match ability {
            Id::Mode { .. } | Id::Granted { .. } => continue,
            Id::Mana { index } => {
                let slot = mana_permanents::ManaSlot::Printed(index);
                txn.first_mana_use(object.id, slot)?
            }
            Id::Activated { index } | Id::Gained { index } => {
                let named = match ability {
                    Id::Gained { .. } => ActivatedAbilityIdentity::Gained { index },
                    _ => ActivatedAbilityIdentity::Printed { index },
                };
                if matches!(ability, Id::Gained { .. })
                    && !matches!(
                        gained[index as usize].resolve(txn)?,
                        copiable_identity::Gained::Activated(_)
                    )
                {
                    continue;
                }
                let origin = txn.activated_origin(object.id, named)?;
                match stack_costs::ActivationUse::first(object.id, origin) {
                    Some(first) => first,
                    None => continue,
                }
            }
        };
        let Some((once, used)) = txn
            .activation_limit(&first)
            .and_then(|limit| visible_limit(txn, first.clone(), limit))
        else {
            continue;
        };
        let text = (txn.face_definition(first.key)?.source_labels.as_ref()).and_then(|labels| {
            let block = match first.ability {
                stack_costs::UsedAbility::Mana { index } => labels.mana.get(index as usize),
                stack_costs::UsedAbility::Activated { index } => {
                    labels.activated.get(index as usize)
                }
                stack_costs::UsedAbility::Given { .. } => None,
            };
            let line = decision_context::block_line(labels, None, *block?)?;
            // CR 207.2: reminder text has no effect on play.
            let bare = line
                .strip_suffix(')')
                .and_then(|line| line.rsplit_once(" ("));
            Some(bare.map_or(line, |(line, _)| line).to_owned())
        });
        rows.push(VisibleLimitedAbility {
            ability,
            once,
            used,
            text,
        });
    }
    for (modal, rule) in modal::limited_modals(definition) {
        let kept = txn.kept_modes(object.id, rule);
        rows.extend((0..).zip(&modal.labels).filter_map(|(index, line)| {
            let used = kept & (1 << index) != 0;
            (used || !rule.this_turn).then(|| VisibleLimitedAbility {
                ability: Id::Mode {
                    link: rule.link,
                    index,
                },
                once: !rule.this_turn,
                used,
                text: Some(line.clone()),
            })
        }));
    }
    Ok(rows)
}
