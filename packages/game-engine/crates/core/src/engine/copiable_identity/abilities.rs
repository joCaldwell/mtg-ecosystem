//! Copy-gained abilities (`AbilityKey`) and activated-ability origin resolution.
use mtg_contracts::kir::{CopyException, GrantedAbility, StaticEffect};
use mtg_contracts::{ActivatedAbility, ClauseAt, Definition};

use crate::engine::{
    ActivatedAbilityIdentity, GainedAbilityLocation, ObjectId, RulesTxn, StackInstance, StackKind,
    VisibleGainedAbility, ability_layers, decision_context,
};

use super::{AbilityKey, AbilityList, CopiableView, Gained, ValuesKey};

impl AbilityKey {
    pub(in crate::engine) fn resolve(self, txn: &RulesTxn) -> Result<Gained<'_>, String> {
        if self.key.lock.is_some()
            && matches!(self.location, GainedAbilityLocation::Exception { .. })
        {
            return Err("locked copy exception face".into());
        }
        let face = txn.face_definition(self.key)?;
        match self.location {
            GainedAbilityLocation::Printed { index } => face
                .activated
                .get(index as usize)
                .map(Gained::Activated)
                .ok_or_else(|| "missing gained activation".into()),
            GainedAbilityLocation::Exception {
                static_index,
                exception_index,
            } => match exception_ability(face, static_index, exception_index)? {
                GrantedAbility::Activated(a) => Ok(Gained::Activated(a)),
                GrantedAbility::Triggered(a) => Ok(Gained::Triggered(a)),
                GrantedAbility::Mana(_) => Err("copy exception mana ability".into()),
                GrantedAbility::Static(_) => Err("copy exception static ability".into()),
            },
        }
    }

    pub(in crate::engine) fn triggered(
        self,
        txn: &RulesTxn,
    ) -> Result<&mtg_contracts::TriggeredAbility, String> {
        match self.resolve(txn)? {
            Gained::Triggered(a) => Ok(a),
            Gained::Activated(_) => Err("expected a gained trigger".into()),
        }
    }

    pub(in crate::engine) fn text(self, txn: &RulesTxn) -> Option<&str> {
        match self.location {
            GainedAbilityLocation::Printed { .. } => None,
            GainedAbilityLocation::Exception {
                static_index,
                exception_index,
            } => {
                let labels = txn.face_definition(self.key).ok()?.source_labels.as_ref()?;
                decision_context::block_line(
                    labels,
                    Some(ClauseAt::Static {
                        static_ability: static_index,
                        change: exception_index,
                    }),
                    *labels.statics.get(static_index as usize)?,
                )
            }
        }
    }

    pub(in crate::engine) fn visible(self, txn: &RulesTxn) -> Result<VisibleGainedAbility, String> {
        Ok(VisibleGainedAbility {
            oracle_id: txn.key_oracle_id(self.key)?.unwrap_or_default(),
            face: self.key.face().into(),
            location: self.location,
            text: self.text(txn).map(str::to_owned),
        })
    }
}

pub(in crate::engine) fn exception_ability(
    face: &Definition,
    static_index: u32,
    exception_index: u32,
) -> Result<&GrantedAbility, String> {
    if let Some(StaticEffect::EnterAsCopy { exceptions, .. }) = face
        .static_abilities
        .get(static_index as usize)
        .map(|s| &s.effect)
        && let Some(CopyException::Ability { ability }) = exceptions.get(exception_index as usize)
    {
        return Ok(ability);
    }
    Err("unknown copy exception ability".into())
}

impl RulesTxn {
    /// CR 602.2: the activated ability `ability` of `object`, as its
    /// copiable values now give it. Its presence and permission are the
    /// caller's to check.
    #[inline]
    pub(crate) fn object_activated(
        &self,
        object: ObjectId,
        ability: ability_layers::ActivatedKey,
    ) -> Result<&ActivatedAbility, String> {
        object_activated(self, object, ability)
    }

    /// CR 113.7a, 602.2a, 707.9a: the values that define `ability` of
    /// `object` and the identity its stack item keeps: a printed ability
    /// keeps `object`'s values, a granted one its grantor's, and a gained one
    /// the face it is printed on, as that printed ability. No stack item
    /// holds a gained identity.
    #[inline]
    pub(crate) fn activated_origin(
        &self,
        object: ObjectId,
        ability: ability_layers::ActivatedKey,
    ) -> Result<(ValuesKey, ability_layers::ActivatedKey), String> {
        activated_origin(self, object, ability)
    }

    /// CR 113.7a, 602.2: the activated ability a stack item came from, read
    /// from the face it was activated from, so it resolves after its source
    /// leaves or transforms.
    #[inline]
    pub(crate) fn entry_activated(
        &self,
        entry: &StackInstance,
    ) -> Result<&ActivatedAbility, String> {
        entry_activated(self, entry)
    }

    #[inline]
    pub(crate) fn kind_activated(
        &self,
        kind: &StackKind,
        source: ValuesKey,
    ) -> Result<&ActivatedAbility, String> {
        kind_activated(self, kind, source)
    }
}

fn object_activated(
    txn: &RulesTxn,
    object: ObjectId,
    ability: ability_layers::ActivatedKey,
) -> Result<&ActivatedAbility, String> {
    match ability {
        ActivatedAbilityIdentity::Printed { index } => txn
            .copiable_definition(object)?
            .activated
            .get(index as usize)
            .ok_or_else(|| "unknown activated ability".into()),
        // CR 113.10a, 613.1f: a granted ability exists while its row does.
        ActivatedAbilityIdentity::Granted { grant } => txn
            .granted_activated_abilities(object)?
            .into_iter()
            .find_map(|(key, ability)| (key == grant).then_some(ability))
            .ok_or_else(|| "ability is not granted".into()),
        ActivatedAbilityIdentity::Gained { index } => {
            let gained = txn
                .gained_abilities(txn.current(object)?)
                .get(index as usize)
                .ok_or("unknown gained ability")?;
            match gained.resolve(txn)? {
                Gained::Activated(a) => Ok(a),
                Gained::Triggered(_) => Err("cannot activate a trigger".into()),
            }
        }
        ActivatedAbilityIdentity::Exception { .. } => Err("stack-only copy exception".into()),
    }
}

fn activated_origin(
    txn: &RulesTxn,
    object: ObjectId,
    ability: ability_layers::ActivatedKey,
) -> Result<(ValuesKey, ability_layers::ActivatedKey), String> {
    Ok(match ability {
        ActivatedAbilityIdentity::Printed { index } => {
            let (key, index) = txn
                .copiable_values(CopiableView::Live(object))?
                .origin(AbilityList::Activated, index)?;
            (key, ActivatedAbilityIdentity::Printed { index })
        }
        // CR 113.7a, 607.2a: a borrowed ability is the exiled card's printed
        // one, as a copy-gained ability is its giver's.
        ActivatedAbilityIdentity::Granted {
            grant:
                ability_layers::GrantKey::Borrowed {
                    member,
                    position: mtg_view::BorrowedPosition::Activated { index },
                    ..
                },
        } => (
            txn.values_key(member)
                .unwrap_or_else(|_| ValuesKey::of_card(member)),
            ActivatedAbilityIdentity::Printed { index },
        ),
        ActivatedAbilityIdentity::Granted { grant } => {
            let (key, grant) = ability_layers::grant_origin(txn, grant)?;
            (key, ActivatedAbilityIdentity::Granted { grant })
        }
        ActivatedAbilityIdentity::Gained { index } => {
            let gained = *txn
                .gained_abilities(txn.current(object)?)
                .get(index as usize)
                .ok_or("unknown gained ability")?;
            let stacked = match gained.location {
                GainedAbilityLocation::Printed { index } => {
                    ActivatedAbilityIdentity::Printed { index }
                }
                GainedAbilityLocation::Exception {
                    static_index,
                    exception_index,
                } => ActivatedAbilityIdentity::Exception {
                    static_index,
                    exception_index,
                },
            };
            (gained.key, stacked)
        }
        ActivatedAbilityIdentity::Exception { .. } => {
            return Err("stack-only copy exception".into());
        }
    })
}

fn entry_activated<'txn>(
    txn: &'txn RulesTxn,
    entry: &StackInstance,
) -> Result<&'txn ActivatedAbility, String> {
    kind_activated(txn, &entry.kind, entry.program_key()?)
}

/// CR 113.7a: the activated ability `kind` names, read from the face of
/// its source it was activated from (`source`), or from its grantor's face.
fn kind_activated<'txn>(
    txn: &'txn RulesTxn,
    kind: &StackKind,
    source: ValuesKey,
) -> Result<&'txn ActivatedAbility, String> {
    let StackKind::Activated { ability, .. } = kind else {
        return Err("stack item is not an activated ability".into());
    };
    match *ability {
        ActivatedAbilityIdentity::Printed { index } => txn
            .face_definition(source)?
            .activated
            .get(index as usize)
            .ok_or_else(|| "missing activated ability".into()),
        ActivatedAbilityIdentity::Granted { grant } => {
            let grantor = kind
                .grantor_key()
                .ok_or("granted ability without its grantor")?;
            ability_layers::granted_activated(txn.face_definition(grantor)?, grant)
        }
        ActivatedAbilityIdentity::Exception {
            static_index,
            exception_index,
        } => exception_activation(txn, source, static_index, exception_index),
        ActivatedAbilityIdentity::Gained { .. } => {
            Err("a stack item holds a gained ability".into())
        }
    }
}

pub(in crate::engine) fn exception_activation(
    txn: &RulesTxn,
    key: ValuesKey,
    static_index: u32,
    exception_index: u32,
) -> Result<&ActivatedAbility, String> {
    let origin = AbilityKey {
        key,
        location: GainedAbilityLocation::Exception {
            static_index,
            exception_index,
        },
    };
    match origin.resolve(txn)? {
        Gained::Activated(a) => Ok(a),
        Gained::Triggered(_) => Err("expected a copy-gained activation".into()),
    }
}
