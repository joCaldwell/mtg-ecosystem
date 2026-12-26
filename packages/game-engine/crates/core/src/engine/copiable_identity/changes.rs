//! Copy-value manipulation (`CopiedValues`) and copy-exception characteristic/keyword transforms.
use mtg_contracts::kir::{
    Amount, Change, ChangeOp, ColorsValue, CopyChange, GrantedAbility, Layer,
};
use mtg_contracts::{
    Characteristics, ClauseAt, Definition, Instruction, Keyword, ManaCost, SpellProgram,
};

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

    pub(crate) fn changes(&self) -> &[CopyChange] {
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
    pub(crate) fn change(&mut self, changes: &[CopyChange]) {
        match self {
            Self::Card { changes: own, .. }
            | Self::FaceDown { changes: own, .. }
            | Self::Merged { changes: own, .. } => own.extend_from_slice(changes),
        }
    }

    /// CR 707.9a-b: adds what `exceptions` gain and change, which is part of
    /// the copied values and comes after the original's own. They are printed
    /// on the face `key` names, where `at` finds each of them. `this` is "this
    /// ability", the one a stack item is.
    pub(in crate::engine) fn except(
        &mut self,
        exceptions: &[CopyChange],
        (key, at): (ValuesKey, impl Fn(u32) -> ClauseAt),
        this: Option<AbilityKey>,
    ) -> Result<(), String> {
        for (index, exception) in (0..).zip(exceptions) {
            match exception {
                CopyChange::Ability { .. } => self.gain(AbilityKey {
                    key,
                    location: GainedAbilityLocation::Exception { at: at(index) },
                }),
                CopyChange::ThisAbility {} => {
                    self.gain(this.ok_or("a copy effect with no ability to name")?)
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
    pub(crate) fn shown_changes(&self) -> Vec<CopyChange> {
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
        self.changes().iter().all(CopyChange::copiable)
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

/// Where the exceptions of the static ability at `static_ability` are.
pub(in crate::engine) fn static_clause(static_ability: u32) -> impl Fn(u32) -> ClauseAt {
    move |change| ClauseAt::Static {
        static_ability,
        change,
    }
}

/// CR 707.8a, 707.9b: a double-faced token keeps the modified copiable
/// values of both faces, regardless of which face enters face up.
pub(crate) fn change_definition(definition: &mut Definition, changes: &[CopyChange]) {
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
/// its name, characteristics and keywords changed, each quoted ability added
/// after its own, and a characteristic-defining ability that defines a value an
/// exception sets not copied.
pub(super) fn change_face(definition: &mut Definition, changes: &[CopyChange]) {
    if let Some(name) = changed_name(changes) {
        definition.name = name.to_owned();
    }
    change_characteristics(&mut definition.characteristics, changes);
    change_keywords(&mut definition.keywords, changes);
    for (ability, text) in changes.iter().filter_map(CopyChange::ability) {
        add_ability(definition, ability, text);
    }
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

/// CR 707.9a: `ability` as one of `definition`'s own, on a line of its own.
fn add_ability(definition: &mut Definition, ability: &GrantedAbility, text: &str) {
    let labels = definition.source_labels.as_mut();
    let line = labels.map(|labels| {
        let line = labels.blocks.len() as u32;
        labels.blocks.push(text.to_owned());
        if !labels.text.is_empty() {
            labels.text.push('\n');
        }
        labels.text.push_str(text);
        match ability {
            GrantedAbility::Activated(_) => labels.activated.push(line),
            GrantedAbility::Triggered(_) => labels.triggered.push(line),
            // `CopyChange` has no other.
            GrantedAbility::Mana(_) | GrantedAbility::Static(_) => {}
        }
        line
    });
    let relabel = |program: &mut SpellProgram| {
        for Instruction::Kernel { source_block, .. } in &mut program.instructions {
            *source_block = line.unwrap_or(*source_block);
        }
    };
    match ability.clone() {
        GrantedAbility::Activated(mut ability) => {
            relabel(&mut ability.program);
            definition.activated.push(ability);
        }
        GrantedAbility::Triggered(mut ability) => {
            relabel(&mut ability.program);
            definition.triggered.push(ability);
        }
        GrantedAbility::Mana(_) | GrantedAbility::Static(_) => {}
    }
}

/// CR 707.9b: the name copy exceptions leave a copy with, if they change it.
pub(super) fn changed_name(changes: &[CopyChange]) -> Option<&str> {
    changes
        .iter()
        .rev()
        .find_map(|change| match change.change()? {
            Change::Name { name } => Some(name.as_str()),
            _ => None,
        })
}

/// CR 707.9b, 707.9d: each change of a characteristic in turn, as a
/// continuous effect makes it: types as layer 4 changes them, colors, base
/// power and toughness, and no mana cost, which leaves mana value 0
/// (CR 202.3a).
pub(super) fn change_characteristics(
    characteristics: &mut Characteristics,
    changes: &[CopyChange],
) {
    let printed = characteristics.clone();
    for change in changes {
        if matches!(change, CopyChange::NoManaCost {}) {
            characteristics.no_mana_cost = true;
            characteristics.mana_cost = ManaCost::default();
            characteristics.hybrid_mana.clear();
            characteristics.mana_cost_x = 0;
            characteristics.front_face_mana_value = None;
        }
        match change.change() {
            Some(Change::Colors {
                op,
                colors: ColorsValue::Listed { colors },
            }) => {
                if *op == ChangeOp::Set {
                    characteristics.colors.clear();
                }
                for color in colors {
                    if !characteristics.colors.contains(color) {
                        characteristics.colors.push(*color);
                    }
                }
            }
            Some(Change::SetPowerToughness { power, toughness }) => {
                let fixed =
                    |stat: &Option<Amount>| stat.as_ref().and_then(Amount::as_fixed).cloned();
                characteristics.power = fixed(power);
                characteristics.toughness = fixed(toughness);
            }
            Some(change) if change.layer() == Layer::Type => {
                layers::types::apply_type_change(characteristics, change, &printed, &mut false)
            }
            _ => {}
        }
    }
}

/// CR 707.9a: each added keyword once, unless its instances add up.
pub(super) fn change_keywords(keywords: &mut Vec<Keyword>, changes: &[CopyChange]) {
    for change in changes {
        if let Some(Change::AddKeywords { keywords: added }) = change.change() {
            for keyword in added {
                if keyword.joins(keywords.iter()) {
                    keywords.push(keyword.clone());
                }
            }
        }
    }
}
