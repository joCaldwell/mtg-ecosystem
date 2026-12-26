use super::*;

/// The intrinsic ability for a basic land type, an index into this source's
/// printed mana abilities, or a mana ability a battlefield static grants it
/// now, named by its grant (`VisibleObject::granted_abilities`, CR 113.10a).
#[mtg_de::via_value]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "ability", rename_all = "snake_case", deny_unknown_fields)]
#[serde(bound(deserialize = "O: Deserialize<'de>, E: Deserialize<'de>"))]
#[schemars(rename = "ManaAbilityIdentity")]
pub enum ManaAbilityIdentity<O = ObjectHandle, E = EffectHandle> {
    Intrinsic { color: Color },
    Printed { index: u32 },
    Granted { grant: GrantedAbilityId<O, E> },
}

impl<O, E> ManaAbilityIdentity<O, E> {
    pub fn map_handles<T, F>(
        self,
        convert: impl FnMut(O) -> T,
        effect: impl FnOnce(E) -> F,
    ) -> ManaAbilityIdentity<T, F> {
        match self {
            Self::Intrinsic { color } => ManaAbilityIdentity::Intrinsic { color },
            Self::Printed { index } => ManaAbilityIdentity::Printed { index },
            Self::Granted { grant } => ManaAbilityIdentity::Granted {
                grant: grant.map_handles(convert, effect),
            },
        }
    }
}

/// CR 602.1, 602.2: the activated ability an action activates or a stack
/// item came from: an index into its source's printed activated abilities,
/// an activated ability a battlefield static or a resolved effect grants
/// it, named by its grant (`VisibleObject::granted_abilities`, CR 113.10a),
/// or one its copiable values gained from a copy exception, an index into
/// `VisibleObject::gained_abilities` (CR 707.9a). A gained ability is part
/// of the copiable values (layer 1), not a grant (layer 6); only an action
/// names one, and its stack item names the defining activation or exception.
#[mtg_de::via_value]
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(tag = "ability", rename_all = "snake_case", deny_unknown_fields)]
#[serde(bound(deserialize = "O: Deserialize<'de>, E: Deserialize<'de>"))]
#[schemars(rename = "ActivatedAbilityIdentity")]
pub enum ActivatedAbilityIdentity<O = ObjectHandle, E = EffectHandle> {
    Printed {
        index: u32,
    },
    Granted {
        grant: GrantedAbilityId<O, E>,
    },
    Gained {
        index: u32,
    },
    /// CR 113.7a: the stack retains the quote's position on its defining face.
    Exception {
        static_index: u32,
        exception_index: u32,
    },
}

impl<O, E> ActivatedAbilityIdentity<O, E> {
    /// The printed index this identity names.
    pub fn printed_index(&self) -> Option<u32> {
        match self {
            Self::Printed { index } => Some(*index),
            Self::Granted { .. } | Self::Gained { .. } | Self::Exception { .. } => None,
        }
    }
    /// The grant this identity names.
    pub fn granted(&self) -> Option<&GrantedAbilityId<O, E>> {
        match self {
            Self::Granted { grant } => Some(grant),
            Self::Printed { .. } | Self::Gained { .. } | Self::Exception { .. } => None,
        }
    }
    pub fn map_handles<T, F>(
        self,
        convert: impl FnMut(O) -> T,
        effect: impl FnOnce(E) -> F,
    ) -> ActivatedAbilityIdentity<T, F> {
        match self {
            Self::Printed { index } => ActivatedAbilityIdentity::Printed { index },
            Self::Gained { index } => ActivatedAbilityIdentity::Gained { index },
            Self::Exception {
                static_index,
                exception_index,
            } => ActivatedAbilityIdentity::Exception {
                static_index,
                exception_index,
            },
            Self::Granted { grant } => ActivatedAbilityIdentity::Granted {
                grant: grant.map_handles(convert, effect),
            },
        }
    }
    pub fn try_map_handles<T, F, X>(
        self,
        convert: impl FnMut(O) -> Result<T, X>,
        effect: impl FnOnce(E) -> Result<F, X>,
    ) -> Result<ActivatedAbilityIdentity<T, F>, X> {
        Ok(match self {
            Self::Printed { index } => ActivatedAbilityIdentity::Printed { index },
            Self::Gained { index } => ActivatedAbilityIdentity::Gained { index },
            Self::Exception {
                static_index,
                exception_index,
            } => ActivatedAbilityIdentity::Exception {
                static_index,
                exception_index,
            },
            Self::Granted { grant } => ActivatedAbilityIdentity::Granted {
                grant: grant.try_map_handles(convert, effect)?,
            },
        })
    }
}

/// CR 113.10a, 613.1f: a granted ability named by its grant, never by a
/// position in the recipient's current list, so another grant leaving
/// never renames it.
/// - `Static`: the granting object, the index of its printed static
///   ability and that static's change. Once the grantor leaves, its handle
///   no longer resolves.
/// - `Effect`: a resolved continuous effect (CR 611.2c) or an emblem
///   (CR 114.4), the grant step of the face whose instruction created it,
///   and that step's change; an emblem's changes count through its statics.
///   Once the effect ends, its handle no longer resolves; an ability on the
///   stack still stands alone (CR 113.7a).
/// - `Borrowed`: a static that gives the abilities of other cards
///   (CR 607.2a): its granting change, the incarnation of the card the
///   ability is printed on, and the ability's position on that card.
///
/// `inner` names a quote inside the static ability the rest names.
#[mtg_de::via_value]
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(tag = "grant", rename_all = "snake_case", deny_unknown_fields)]
#[serde(bound(deserialize = "O: Deserialize<'de>, E: Deserialize<'de>"))]
#[schemars(rename = "GrantedAbilityId")]
pub enum GrantedAbilityId<O = ObjectHandle, E = EffectHandle> {
    Static {
        grantor: O,
        static_ability: u32,
        change: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        inner: Option<InnerGrant<O>>,
    },
    Effect {
        effect: E,
        step: u32,
        change: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        inner: Option<InnerGrant<O>>,
    },
    Borrowed {
        grantor: O,
        static_ability: u32,
        change: u32,
        /// CR 602.5c: the object that lent this instance, even when
        /// another object or effect supplied the text.
        via: O,
        /// CR 113.2c: when borrowing a borrowed ability, which grant
        /// on the lender supplied this instance in the current layer.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        parent: Option<u32>,
        member: O,
        effect: Option<E>,
        position: BorrowedPosition,
    },
}

/// Which activated ability of a card a `GrantedAbilityId::Borrowed` names: an
/// index into its printed activated or mana abilities, or the intrinsic mana
/// ability of a basic land type (CR 305.6).
#[mtg_de::via_value]
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum BorrowedPosition {
    /// CR 113.10a: a grant is addressed on the last face that supplied
    /// the words. A chain of borrowers never nests grant identities.
    Given {
        place: GivenPlace,
        change: u32,
        inner: Option<u32>,
    },
    Activated {
        index: u32,
    },
    Mana {
        index: u32,
    },
    Intrinsic {
        color: Color,
    },
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum GivenPlace {
    Static(u32),
    Effect(u32),
}

/// CR 113.10a: a quote inside a given static ability: the object that has
/// that static ability, and the static's change.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(deny_unknown_fields)]
#[serde(bound(deserialize = "O: Deserialize<'de>"))]
#[schemars(rename = "InnerGrant")]
pub struct InnerGrant<O = ObjectHandle> {
    pub holder: O,
    pub change: u32,
}

impl<O, E> GrantedAbilityId<O, E> {
    /// The object whose static ability grants it.
    pub fn grantor(&self) -> Option<&O> {
        match self {
            Self::Static { inner, .. } | Self::Effect { inner, .. } if inner.is_some() => {
                inner.as_ref().map(|inner| &inner.holder)
            }
            Self::Static { grantor, .. } | Self::Borrowed { grantor, .. } => Some(grantor),
            Self::Effect { .. } => None,
        }
    }
    pub fn as_ref(&self) -> GrantedAbilityId<&O, &E> {
        fn within<O>(inner: &Option<InnerGrant<O>>) -> Option<InnerGrant<&O>> {
            inner.as_ref().map(InnerGrant::as_ref)
        }
        match self {
            Self::Static {
                grantor,
                static_ability,
                change,
                inner,
            } => GrantedAbilityId::Static {
                grantor,
                static_ability: *static_ability,
                change: *change,
                inner: within(inner),
            },
            Self::Borrowed {
                grantor,
                static_ability,
                change,
                via,
                parent,
                member,
                effect: from,
                position,
            } => GrantedAbilityId::Borrowed {
                grantor,
                static_ability: *static_ability,
                change: *change,
                via,
                parent: *parent,
                member,
                effect: from.as_ref(),
                position: *position,
            },
            Self::Effect {
                effect,
                step,
                change,
                inner,
            } => GrantedAbilityId::Effect {
                effect,
                step: *step,
                change: *change,
                inner: within(inner),
            },
        }
    }
    pub fn map_handles<T, F>(
        self,
        mut convert: impl FnMut(O) -> T,
        effect: impl FnOnce(E) -> F,
    ) -> GrantedAbilityId<T, F> {
        let mapped = self.try_map_handles::<_, _, std::convert::Infallible>(
            |object| Ok(convert(object)),
            |id| Ok(effect(id)),
        );
        match mapped {
            Ok(grant) => grant,
            Err(never) => match never {},
        }
    }
    pub fn map_handles_ref<T, F>(
        &self,
        convert: impl FnMut(&O) -> T,
        effect: impl FnOnce(&E) -> F,
    ) -> GrantedAbilityId<T, F> {
        self.as_ref().map_handles(convert, effect)
    }
    pub fn try_map_handles<T, F, X>(
        self,
        mut convert: impl FnMut(O) -> Result<T, X>,
        effect: impl FnOnce(E) -> Result<F, X>,
    ) -> Result<GrantedAbilityId<T, F>, X> {
        Ok(match self {
            Self::Static {
                grantor,
                static_ability,
                change,
                inner,
            } => GrantedAbilityId::Static {
                grantor: convert(grantor)?,
                static_ability,
                change,
                inner: inner.map(|inner| inner.try_map(&mut convert)).transpose()?,
            },
            Self::Borrowed {
                grantor,
                static_ability,
                change,
                via,
                parent,
                member,
                effect: from,
                position,
            } => GrantedAbilityId::Borrowed {
                grantor: convert(grantor)?,
                static_ability,
                change,
                via: convert(via)?,
                parent,
                member: convert(member)?,
                effect: from.map(effect).transpose()?,
                position,
            },
            Self::Effect {
                effect: id,
                step,
                change,
                inner,
            } => GrantedAbilityId::Effect {
                effect: effect(id)?,
                step,
                change,
                inner: inner.map(|inner| inner.try_map(&mut convert)).transpose()?,
            },
        })
    }
}

impl<O> InnerGrant<O> {
    fn as_ref(&self) -> InnerGrant<&O> {
        InnerGrant {
            holder: &self.holder,
            change: self.change,
        }
    }
    fn try_map<T, X>(
        self,
        convert: &mut impl FnMut(O) -> Result<T, X>,
    ) -> Result<InnerGrant<T>, X> {
        Ok(InnerGrant {
            holder: convert(self.holder)?,
            change: self.change,
        })
    }
}

/// One ability a battlefield static or a resolved effect grants an object
/// (CR 113.10a, 613.1f): its grant identity, display kind, line text, and
/// minimal planner flags.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[serde(bound(deserialize = "O: Deserialize<'de>, E: Deserialize<'de>"))]
#[schemars(rename = "VisibleGrantedAbility")]
pub struct VisibleGrantedAbility<O = ObjectHandle, E = EffectHandle> {
    pub id: GrantedAbilityId<O, E>,
    pub kind: GrantedAbilityKind,
    /// CR 113.10a: the granting line, named by its grantor, as the decision
    /// labels show it. Absent when the grantor has no printed line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// Printed card whose static or grant step defines this ability, or the
    /// card a borrowed one is printed on (used by `mana_advice` to look up
    /// the granted mana ability in the catalog).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grantor_oracle_id: Option<String>,
    /// Face of `grantor_oracle_id` defining the grant (omitted for front face).
    #[serde(default, skip_serializing_if = "ViewCardFace::is_front")]
    pub grantor_face: ViewCardFace,
    /// Granted mana ability reads power or toughness (used by `mana_advice`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub mana_reads_pt: bool,
    /// Granted triggered ability watches a mana tap (used by `mana_advice`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub mana_tap_trigger: bool,
}

impl<O, E> VisibleGrantedAbility<O, E> {
    pub fn map_handles<T, F>(
        self,
        convert: impl FnMut(O) -> T,
        effect: impl FnOnce(E) -> F,
    ) -> VisibleGrantedAbility<T, F> {
        VisibleGrantedAbility {
            id: self.id.map_handles(convert, effect),
            kind: self.kind,
            text: self.text,
            grantor_oracle_id: self.grantor_oracle_id,
            grantor_face: self.grantor_face,
            mana_reads_pt: self.mana_reads_pt,
            mana_tap_trigger: self.mana_tap_trigger,
        }
    }
    pub fn map_handles_ref<T, F>(
        &self,
        convert: impl FnMut(&O) -> T,
        effect: impl FnOnce(&E) -> F,
    ) -> VisibleGrantedAbility<T, F> {
        VisibleGrantedAbility {
            id: self.id.map_handles_ref(convert, effect),
            kind: self.kind,
            text: self.text.clone(),
            grantor_oracle_id: self.grantor_oracle_id.clone(),
            grantor_face: self.grantor_face,
            mana_reads_pt: self.mana_reads_pt,
            mana_tap_trigger: self.mana_tap_trigger,
        }
    }
}
