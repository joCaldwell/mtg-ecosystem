//! Copy-value manipulation (`CopiedValues`) and copy-exception characteristic/keyword transforms.
use mtg_contracts::kir::{Change, CopyException, Supertype};
use mtg_contracts::{CardKind, Characteristics, ClauseAt, Definition, Keyword, ManaCost};

use crate::engine::{CardId, FaceDown, GainedAbilityLocation, ObjectId, RulesTxn, layers, tokens};

use super::oracle::card_oracle_id;
use super::values::own_gained;
use super::{AbilityKey, CopiableView, CopiedValues, ValuesKey};

impl<C> CopiedValues<C> {
    /// CR 707.2, 707.9: change only the identity namespace of the frozen
    /// values, including each ability's own printed origin.
    pub(in crate::engine) fn try_map_cards<T, E>(
        &self,
        card: impl Fn(&C) -> Result<T, E>,
    ) -> Result<CopiedValues<T>, E> {
        self.map_cards(&card)
    }

    fn map_cards<T, E>(&self, card: &impl Fn(&C) -> Result<T, E>) -> Result<CopiedValues<T>, E> {
        let remap = |key: &ValuesKey<C>| -> Result<_, E> {
            Ok(ValuesKey {
                card: card(&key.card)?,
                face: key.face,
                lock: key.lock,
                twin: key.twin,
            })
        };
        let gained = self
            .gained()
            .iter()
            .map(|ability| {
                Ok(AbilityKey {
                    key: remap(&ability.key)?,
                    location: ability.location,
                })
            })
            .collect::<Result<_, E>>()?;
        let changes = self.changes().to_vec();
        Ok(match self {
            Self::Card { key, .. } => CopiedValues::Card {
                key: remap(key)?,
                gained,
                changes,
            },
            Self::FaceDown { origin, .. } => CopiedValues::FaceDown {
                origin: *origin,
                gained,
                changes,
            },
            Self::Merged {
                host,
                covered,
                component,
                down,
                over,
                timestamp,
                ..
            } => CopiedValues::Merged {
                host: host
                    .as_ref()
                    .map(|host| host.map_cards(card).map(Box::new))
                    .transpose()?,
                covered: *covered,
                component: remap(component)?,
                down: *down,
                over: *over,
                timestamp: *timestamp,
                gained,
                changes,
            },
        })
    }

    pub(in crate::engine) fn gained(&self) -> &[AbilityKey<C>] {
        match self {
            Self::Card { gained, .. }
            | Self::FaceDown { gained, .. }
            | Self::Merged { gained, .. } => gained,
        }
    }

    pub(in crate::engine) fn gain(&mut self, ability: AbilityKey<C>) {
        match self {
            Self::Card { gained, .. }
            | Self::FaceDown { gained, .. }
            | Self::Merged { gained, .. } => gained.push(ability),
        }
    }

    pub(crate) fn changes(&self) -> &[CopyException] {
        match self {
            Self::Card { changes, .. }
            | Self::FaceDown { changes, .. }
            | Self::Merged { changes, .. } => changes,
        }
    }
}

impl CopiedValues {
    /// CR 707.8: the values of the one face `key` names, with no exceptions.
    pub(in crate::engine) fn plain(key: ValuesKey) -> Self {
        Self::Card {
            key,
            gained: vec![],
            changes: vec![],
        }
    }

    /// CR 707.2, 707.3: the values `original` has now, which a copy of it
    /// takes, what its exceptions gained and changed included.
    pub(crate) fn of(txn: &RulesTxn, original: ObjectId) -> Result<Self, String> {
        let live = txn.current(original)?;
        Self::seen(
            txn,
            CopiableView::Live(original),
            (live.face_down, txn.effective_copy(live)),
            txn.gained_abilities(live).to_vec(),
        )
    }

    /// CR 608.2h: [`Self::of`], or for a permanent that has left, from the
    /// facts it had there.
    pub(in crate::engine) fn known(txn: &RulesTxn, original: ObjectId) -> Result<Self, String> {
        if txn.current(original).is_ok() {
            return Self::of(txn, original);
        }
        let facts = tokens::departed_original(txn, original)?;
        let gained = match (&facts.face_down, &facts.copy) {
            (Some(_), _) => &[],
            (None, Some(copy)) => copy.gained(),
            (None, None) => own_gained(txn, original.card),
        };
        let status = (facts.face_down, facts.copy.as_ref());
        Self::seen(txn, facts.view(), status, gained.to_vec())
    }

    /// The values `view` shows of an object with this status and copy effect.
    fn seen(
        txn: &RulesTxn,
        view: CopiableView<'_>,
        (face_down, copy): (Option<FaceDown>, Option<&Self>),
        gained: Vec<AbilityKey>,
    ) -> Result<Self, String> {
        if face_down.is_none()
            && let Some(copy @ Self::Merged { .. }) = copy
        {
            return txn.frozen_copy(view, copy);
        }
        let values = txn.copiable_values(view)?;
        let changes = values.changes.to_vec();
        Ok(match values.key {
            // CR 709.5b: a copy of a Room has both doors and its own marks.
            Some(key) => Self::Card {
                key: ValuesKey { lock: None, ..key },
                gained,
                changes,
            },
            None => {
                let origin = FaceDown::values(face_down, copy).ok_or("missing face-down values")?;
                Self::FaceDown {
                    origin,
                    gained,
                    changes,
                }
            }
        })
    }

    /// CR 707.9b: adds characteristic `changes` to these values.
    pub(crate) fn change(&mut self, changes: &[CopyException]) {
        match self {
            Self::Card { changes: own, .. }
            | Self::FaceDown { changes: own, .. }
            | Self::Merged { changes: own, .. } => own.extend_from_slice(changes),
        }
    }

    /// CR 707.9a-b: adds what `exceptions` gain and change, which is part of
    /// the copied values. They are those of the "enters as a copy" ability at
    /// `static_index` in the values of `key`.
    pub(in crate::engine) fn except(
        &mut self,
        (key, static_index): (ValuesKey, u32),
        exceptions: &[CopyException],
    ) -> Result<(), String> {
        for (index, exception) in exceptions.iter().enumerate() {
            match exception {
                CopyException::Ability { .. } => self.gain(AbilityKey {
                    key,
                    location: GainedAbilityLocation::Exception {
                        static_index,
                        exception_index: index
                            .try_into()
                            .map_err(|_| "copy exception index limit")?,
                    },
                }),
                CopyException::ThisAbility {} => {
                    return Err("entry copy cannot retain an activation".into());
                }
                change => self.change(std::slice::from_ref(change)),
            }
        }
        Ok(())
    }

    /// CR 707.2: the printed card these values came from, which a copy
    /// effect publishes; face-down values come from none (CR 708.2).
    pub(crate) fn oracle_id(&self, txn: &RulesTxn) -> Result<Option<String>, String> {
        card_oracle_id(txn, self.top_card())
    }

    /// CR 731.2a: the card whose values are these, a merged permanent's top
    /// component's; none for face-down values or the permanent's own.
    pub(crate) fn top_card(&self) -> Option<CardId> {
        match self {
            Self::Card { key, .. } => Some(key.card),
            Self::FaceDown { .. } => None,
            Self::Merged {
                over: true,
                component,
                ..
            } => Some(component.card),
            Self::Merged {
                covered: Some(_), ..
            } => None,
            Self::Merged { host, .. } => host.as_ref()?.top_card(),
        }
    }

    /// CR 707.9b: the copy exceptions in the values the object shows.
    pub(crate) fn shown_changes(&self) -> Vec<CopyException> {
        let mut shown = match self {
            Self::Merged {
                host: Some(host),
                over: false,
                ..
            } => host.shown_changes(),
            _ => vec![],
        };
        shown.extend_from_slice(self.changes());
        shown
    }

    /// CR 731.2e: how the component a face-up object merged over is face
    /// down, if it is.
    pub(crate) fn covered(&self) -> Option<FaceDown> {
        match self {
            Self::Merged { host, covered, .. } => {
                covered.or_else(|| host.as_deref().and_then(Self::covered))
            }
            _ => None,
        }
    }

    /// CR 731.2f: turn every component of a merged permanent face up, or
    /// down with it; `own` is what the permanent's own values had gained.
    pub(in crate::engine) fn turn_components(&mut self, to: Option<FaceDown>, own: &[AbilityKey]) {
        let Self::Merged {
            host,
            covered,
            down,
            gained,
            ..
        } = self
        else {
            return;
        };
        if let Some(host) = host {
            host.turn_components(to, own);
        }
        *down = to.is_some();
        // What a face-up component covered shows its own values again.
        if covered.take().is_some() {
            *gained = (host.as_ref()).map_or(own, |host| host.gained()).to_vec();
        }
    }

    /// CR 731.2f: the cards merged with it that are face down.
    pub(crate) fn turned_components(&self) -> Vec<CardId> {
        let mut turned = vec![];
        let mut values = Some(self);
        while let Some(Self::Merged {
            host,
            component,
            down,
            ..
        }) = values
        {
            if *down {
                turned.push(component.card);
            }
            values = host.as_deref();
        }
        turned
    }

    /// Check saved characteristics and all origin locations on restore.
    pub(crate) fn valid(&self, txn: &RulesTxn) -> bool {
        self.changes().iter().all(CopyException::valid_change)
            && self
                .gained()
                .iter()
                .all(|ability| ability.resolve(txn).is_ok())
            && match self {
                Self::Card { key, .. } => key.lock.is_none() && txn.face_definition(*key).is_ok(),
                Self::FaceDown { origin, .. } => origin.definition(txn).is_ok(),
                Self::Merged {
                    host,
                    covered,
                    component,
                    timestamp,
                    ..
                } => {
                    component.lock.is_none()
                        && txn.face_definition(*component).is_ok()
                        && host.as_ref().is_none_or(|host| host.valid(txn))
                        && covered.is_none_or(|origin| origin.definition(txn).is_ok())
                        && txn.state.rules.timestamps.contains(*timestamp)
                }
            }
    }
}

/// CR 707.8a, 707.9b: a double-faced token keeps the modified copiable
/// values of both faces, regardless of which face enters face up.
pub(crate) fn change_definition(definition: &mut Definition, changes: &[CopyException]) {
    change_face(definition, changes);
    // CR 709.5b: a Room token keeps every lock state's values.
    if let Some(room) = definition.room.as_deref_mut() {
        change_face(&mut room.locked, changes);
        change_face(&mut room.unlocked, changes);
    }
    // The copy basis already selected which parts survive (CR 707.8a,
    // 719.3d). Exceptions must reach every retained part, including a prototype.
    if let Some(back) = definition.back_face.as_deref_mut() {
        change_face(back, changes);
    }
}

/// CR 707.9a, 707.9b, 707.9d: one face with copy exceptions applied:
/// its characteristics and keywords changed, and a characteristic-defining
/// ability that defines a value an exception sets is not copied.
pub(super) fn change_face(definition: &mut Definition, changes: &[CopyException]) {
    change_characteristics(&mut definition.characteristics, changes);
    change_keywords(&mut definition.keywords, changes);
    let replaced =
        |effect: &mtg_contracts::kir::StaticEffect| changes.iter().any(|c| c.replaces(effect));
    if (definition.static_abilities.iter()).any(|a| replaced(&a.effect)) {
        // Work backwards so each removal uses the original ability and label index.
        let statics = &mut definition.static_abilities;
        for index in (0..statics.len()).rev() {
            if !replaced(&statics[index].effect) {
                continue;
            }
            statics.remove(index);
            let Some(labels) = &mut definition.source_labels else {
                continue;
            };
            if index < labels.statics.len() {
                labels.statics.remove(index);
            }
            // Only continuous effects grant abilities, so only later grants move.
            for clause in &mut labels.clauses {
                if let ClauseAt::Static { static_ability, .. } = &mut clause.at
                    && *static_ability as usize > index
                {
                    *static_ability -= 1;
                }
            }
        }
    }
}

/// CR 707.9b, 707.9d: added card types join the others in canonical order
/// (as layer 4 adds them); removed supertypes are gone; an added subtype
/// joins only an object of its correlated card type (CR 205.3d), so it is
/// read after the types, and set creature types replace only creature types
/// (CR 205.1a); a set base power and toughness replace the
/// copied ones; set colors replace the copied ones (CR 105.1); no mana
/// cost leaves mana value 0 (CR 202.3a).
pub(super) fn change_characteristics(
    characteristics: &mut Characteristics,
    changes: &[CopyException],
) {
    for change in changes {
        if let CopyException::Types {
            add,
            remove_supertypes,
        } = change
        {
            let printed = characteristics.clone();
            layers::types::apply_type_change(
                characteristics,
                &Change::AddTypes { kinds: add.clone() },
                &printed,
                &mut false,
            );
            for supertype in remove_supertypes {
                match supertype {
                    Supertype::Legendary => characteristics.legendary = false,
                    Supertype::Basic => characteristics.basic = false,
                    Supertype::Snow => characteristics.snow = false,
                }
            }
        }
    }
    for change in changes {
        match change {
            CopyException::Subtypes {
                add,
                set_creature_types,
            } => {
                if *set_creature_types {
                    characteristics.all_creature_types = false;
                    characteristics.subtypes.retain(|subtype| {
                        mtg_contracts::kir::subtype_card_type(subtype) != Some(CardKind::Creature)
                    });
                }
                for subtype in add {
                    if mtg_contracts::kir::subtype_card_type(subtype)
                        .is_some_and(|kind| characteristics.has_type(kind))
                        && !characteristics.subtypes.contains(subtype)
                    {
                        characteristics.subtypes.push(subtype.clone());
                    }
                }
            }
            CopyException::BasePowerToughness { power, toughness } => {
                characteristics.power = Some(power.clone());
                characteristics.toughness = Some(toughness.clone());
            }
            CopyException::Colors { colors } => characteristics.colors = colors.clone(),
            CopyException::NoManaCost {} => {
                characteristics.no_mana_cost = true;
                characteristics.mana_cost = ManaCost::default();
                characteristics.hybrid_mana.clear();
                characteristics.mana_cost_x = 0;
                characteristics.front_face_mana_value = None;
            }
            _ => {}
        }
    }
}

/// CR 707.9a: each added keyword once, unless its instances add up.
pub(super) fn change_keywords(keywords: &mut Vec<Keyword>, changes: &[CopyException]) {
    for change in changes {
        if let CopyException::Keywords { keywords: added } = change {
            for keyword in added {
                if keyword.joins(keywords.iter()) {
                    keywords.push(keyword.clone());
                }
            }
        }
    }
}
