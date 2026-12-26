//! Grant identity, grantor records and validation, offer ordering, and resolving granted ability definitions.

use super::{GrantEffect, GrantKey, StaticAt, StaticKey, StaticSource};
use crate::engine::{
    ActivatedAbility, Definition, EffectId, GrantedAbilityId, ObjectBefore, ObjectId,
    ResolvedChange, ResolvedEffect, ResolvedEffectKind, RulesTxn, SpellProgram, Zone, actions,
    copiable_identity, publish,
};
use crate::query::GrantedRef;
use mtg_contracts::kir::{Change, GrantedAbility, Rule};
use serde::Serialize;

/// CR 113.10a: the grant the `change`th change of the static ability `key`
/// makes. An emblem's changes count through all its static abilities; a
/// given ability's grant is `inner` to the one that gave it.
pub(super) fn grant_by(txn: &RulesTxn, key: StaticKey, change: u32) -> Result<GrantKey, String> {
    let nested = |holder| Some(mtg_view::InnerGrant { holder, change });
    match (key.source, key.at) {
        (StaticSource::Object(grantor), StaticAt::Printed { index }) => Ok(GrantKey::Static {
            grantor,
            static_ability: index,
            change,
            inner: None,
        }),
        (StaticSource::Emblem(timestamp), StaticAt::Printed { index }) => {
            let emblem = txn.emblem(timestamp)?;
            let (_, step) = (emblem.source.granted()).ok_or("The Ring grants no ability")?;
            let before = &txn.emblem_abilities(emblem)?.1[..index as usize];
            let before = before.iter().map(|ability| changes_of(ability).len());
            Ok(GrantKey::Effect {
                effect: GrantEffect::Emblem { timestamp },
                step,
                change: before.sum::<usize>() as u32 + change,
                inner: None,
            })
        }
        (StaticSource::Object(holder), StaticAt::Given { grant }) => match grant {
            GrantKey::Static {
                grantor,
                static_ability,
                change,
                inner: None,
            } => Ok(GrantKey::Static {
                grantor,
                static_ability,
                change,
                inner: nested(holder),
            }),
            GrantKey::Effect {
                effect,
                step,
                change,
                inner: None,
            } => Ok(GrantKey::Effect {
                effect,
                step,
                change,
                inner: nested(holder),
            }),
            _ => Err("a quote inside two others".into()),
        },
        _ => Err("this static ability grants nothing".into()),
    }
}

fn changes_of(ability: &mtg_contracts::StaticAbility) -> &[Change] {
    match &ability.effect {
        mtg_contracts::kir::StaticEffect::Continuous(lasting) => &lasting.changes,
        _ => &[],
    }
}

/// CR 113.7a: a handle for every seat of what installed `effect`; none for
/// an emblem, which no object still makes last (CR 114.5).
fn installers(
    txn: &RulesTxn,
    effect: GrantEffect,
) -> Result<Vec<publish::StoredObjectHandle>, String> {
    Ok(match effect {
        GrantEffect::Resolved { id } => resolved(txn, id)?.origin.source_handles.clone(),
        GrantEffect::Emblem { .. } => vec![],
    })
}

/// The live resolved effect `id`.
fn resolved(txn: &RulesTxn, id: EffectId) -> Result<&ResolvedEffect, String> {
    txn.state
        .rules
        .effects
        .iter()
        .find(|e| e.id == id)
        .ok_or_else(|| "missing granting effect".into())
}

/// CR 113.7a, 113.10a: what granted an ability, as one game shows it: a
/// static's grantor, or a resolved effect and its installer's handles.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "by", rename_all = "snake_case", deny_unknown_fields)]
pub(in crate::engine) enum GrantedBy {
    Object {
        facts: ObjectBefore,
    },
    Effect {
        effect: GrantEffect,
        installers: Vec<publish::StoredObjectHandle>,
    },
}

/// CR 113.7a. The grant may have ended, but its recorded face must
/// have granted this very ability from the recorded zone.
pub(in crate::engine) fn grant_zone(
    txn: &RulesTxn,
    grant: GrantKey,
    facts: &ObjectBefore,
    key: Option<copiable_identity::ValuesKey>,
) -> bool {
    if matches!(facts.zone, Zone::Battlefield) {
        return true;
    }
    let GrantKey::Static {
        grantor,
        static_ability,
        change,
        inner: None,
    } = grant
    else {
        return false;
    };
    if grantor != facts.object || facts.zone != Zone::Exile {
        return false;
    }
    let Ok(d) = txn.physical_definition(grantor.card) else {
        return false;
    };
    if key.is_some_and(|k| {
        !txn.face_definition(k)
            .is_ok_and(|other| other.oracle_id == d.oracle_id)
    }) {
        return false;
    }
    let Some(s) = d.static_abilities.get(static_ability as usize) else {
        return false;
    };
    matches!(changes_of(s).get(change as usize),Some(Change::GrantAbility{ability:GrantedAbility::Triggered(a)}) if s.grants_from_exile(d,&a.program))
}

impl GrantedBy {
    /// What granted `grant` in `game`. A trigger reads the game it matched
    /// in: a look-back trigger's effect can end with its event (CR 603.10a,
    /// 611.2b), and a target trigger's as costs are paid (CR 601.2c, 601.2h).
    pub(in crate::engine) fn read(game: &RulesTxn, grant: GrantKey) -> Result<Self, String> {
        Ok(match grant {
            // A quote in a quote is a mana ability (`kir::given`), which
            // never goes on the stack.
            GrantKey::Static { inner: Some(_), .. } | GrantKey::Effect { inner: Some(_), .. } => {
                return Err("a quote inside a quote is recorded nowhere".into());
            }
            GrantKey::Static { grantor, .. } => Self::Object {
                facts: game.object_before(grantor)?,
            },
            GrantKey::Effect { effect, .. } => Self::Effect {
                effect,
                installers: installers(game, effect)?,
            },
            // CR 113.7a: an activation of one names the card it is printed on
            // (`copiable_identity::activated_origin`).
            GrantKey::Borrowed { .. } => {
                return Err("borrowed ability recorded by its grant".into());
            }
        })
    }

    /// Whether this is what granted `grant`.
    pub(in crate::engine) fn grants(&self, grant: GrantKey) -> bool {
        match (self, grant) {
            (Self::Object { facts }, GrantKey::Static { grantor, .. }) => facts.object == grantor,
            (Self::Effect { effect, .. }, GrantKey::Effect { effect: named, .. }) => {
                *effect == named
            }
            _ => false,
        }
    }

    /// CR 113.7a, 113.10a: whether this is a valid saved record of what
    /// granted `grant`: a static's grantor as it was on the battlefield, or
    /// an effect with its installer's handle for every seat.
    pub(in crate::engine) fn valid_for(&self, txn: &RulesTxn, grant: GrantKey) -> bool {
        self.grants(grant)
            && match (self, grant) {
                (Self::Object { facts }, _) => {
                    grant_zone(txn, grant, facts, None) && txn.validate_fact_identity(facts).is_ok()
                }
                (
                    Self::Effect { installers, .. },
                    GrantKey::Effect {
                        effect,
                        step,
                        change,
                        inner: None,
                    },
                ) => valid_effect_grant(txn, effect, step, change, installers),
                _ => false,
            }
    }

    /// The record a stack item keeps, with each viewer's handle in the live
    /// game for the grantor or the effect, which may have ended.
    pub(in crate::engine) fn record(
        self,
        txn: &mut RulesTxn,
    ) -> Result<actions::GrantorFacts, String> {
        Ok(match self {
            Self::Object { facts } => actions::GrantorFacts::Object {
                handles: txn.capture_trigger_source_handles(facts.object)?,
                facts,
            },
            Self::Effect { effect, installers } => actions::GrantorFacts::Effect {
                handles: txn.capture_effect_handles(effect.into())?,
                installers,
            },
        })
    }
}

/// CR 113.7a, 113.10a: what granted the live grant `grant`, as a stack item
/// records it.
pub(in crate::engine) fn capture_grant(
    txn: &mut RulesTxn,
    grant: GrantKey,
) -> Result<actions::GrantorFacts, String> {
    GrantedBy::read(txn, grant)?.record(txn)
}

/// CR 113.7a, 113.10a: whether a saved grant and its record agree: exactly
/// a granted ability records what granted it, a static's grant its
/// grantor's facts and an effect's grant the effect's handles, each for
/// every seat. An effect grant naming a live effect names one of its
/// grant changes (CR 611.2c); a stacked one outlives it.
pub(in crate::engine) fn valid_grant_record(
    txn: &RulesTxn,
    grant: Option<GrantKey>,
    record: Option<&actions::GrantorFacts>,
) -> bool {
    match (grant, record) {
        (None, None) => true,
        (
            Some(GrantKey::Static { grantor, .. }),
            Some(actions::GrantorFacts::Object { facts, handles }),
        ) => facts.object == grantor && txn.handles_fit(handles, 1),
        (
            Some(GrantKey::Effect {
                effect,
                step,
                change,
                inner: None,
            }),
            Some(actions::GrantorFacts::Effect {
                handles,
                installers,
            }),
        ) => {
            txn.handles_fit(handles, 1) && valid_effect_grant(txn, effect, step, change, installers)
        }
        _ => false,
    }
}

/// CR 611.2c: whether a saved effect grant names a resolved effect that has
/// ended, or one of a live effect's or emblem's grant changes, and keeps the
/// handles of what installed it.
fn valid_effect_grant(
    txn: &RulesTxn,
    effect: GrantEffect,
    step: u32,
    change: u32,
    installers: &[publish::StoredObjectHandle],
) -> bool {
    match effect {
        GrantEffect::Resolved { id } => {
            txn.handles_fit(installers, 1)
                && resolved(txn, id).map_or(true, |e| match &e.kind {
                    ResolvedEffectKind::Continuous { changes, .. } => matches!(
                        changes.get(change as usize),
                        Some(ResolvedChange::GrantAbility { step: saved }) if *saved == step
                    ),
                    ResolvedEffectKind::Rule { bound, .. } => {
                        bound.step == Some(step) && change == 0
                    }
                    _ => false,
                })
        }
        // CR 800.4a: its owner may have left with it.
        GrantEffect::Emblem { timestamp } => {
            installers.is_empty()
                && txn.emblem(timestamp).map_or(true, |emblem| {
                    (emblem.source.granted()).is_some_and(|(_, made)| made == step)
                })
        }
    }
}

/// A grant's place among its face's grants, apart from what granted it.
pub(in crate::engine) fn grant_place(grant: GrantKey) -> (u8, u32, u32) {
    match grant {
        GrantKey::Static {
            static_ability,
            change,
            ..
        }
        | GrantKey::Borrowed {
            static_ability,
            change,
            ..
        } => (0, static_ability, change),
        GrantKey::Effect { step, change, .. } => (1, step, change),
    }
}

/// CR 113.7a, 113.10a: what supplied a quote before it was borrowed.
/// The game keeps the lending instance for limits, but the stack records
/// the actual object or effect that supplied the ability's text.
pub(in crate::engine) fn quoted_origin(grant: GrantKey) -> Result<GrantKey, String> {
    use mtg_view::{BorrowedPosition, GivenPlace, InnerGrant};
    let GrantKey::Borrowed {
        via,
        member,
        effect,
        position:
            BorrowedPosition::Given {
                place,
                change,
                inner,
            },
        ..
    } = grant
    else {
        return Ok(grant);
    };
    let inner = inner.map(|change| InnerGrant {
        holder: via,
        change,
    });
    Ok(match place {
        GivenPlace::Static(static_ability) => GrantKey::Static {
            grantor: member,
            static_ability,
            change,
            inner,
        },
        GivenPlace::Effect(step) => GrantKey::Effect {
            effect: effect.ok_or("missing borrowed effect")?,
            step,
            change,
            inner,
        },
    })
}

/// CR 113.7a, 113.10a: the values of the face a live grant reads: the
/// static grantor's now, the face whose program created the effect, or the
/// face a borrowed ability is printed on (CR 607.2a); and the grant as a record of it names it on that face, which is one
/// component's of a merged grantor (CR 702.140e).
pub(in crate::engine) fn grant_origin(
    txn: &RulesTxn,
    grant: GrantKey,
) -> Result<(copiable_identity::ValuesKey, GrantKey), String> {
    Ok(match grant {
        GrantKey::Static {
            grantor,
            static_ability,
            change,
            inner,
        } => {
            let origin = txn.static_origin(StaticKey::printed(grantor, static_ability))?;
            let static_ability = (origin.at.index()).ok_or("a printed static has an index")?;
            (
                origin.key,
                GrantKey::Static {
                    grantor,
                    static_ability,
                    change,
                    inner,
                },
            )
        }
        GrantKey::Effect {
            effect: GrantEffect::Emblem { timestamp },
            ..
        } => {
            let from = txn.emblem(timestamp)?.source.granted();
            (from.ok_or("The Ring grants no ability")?.0, grant)
        }
        GrantKey::Effect {
            effect: GrantEffect::Resolved { id },
            ..
        } => (
            resolved(txn, id)?
                .origin
                .face_key()
                .ok_or("missing grant face")?,
            grant,
        ),
        GrantKey::Borrowed {
            member, position, ..
        } => {
            use copiable_identity::{AbilityList, CopiableView, ValuesKey};
            use mtg_view::{BorrowedPosition, GivenPlace};
            let mut normalized = grant;
            let GrantKey::Borrowed { position: at, .. } = &mut normalized else {
                unreachable!()
            };
            let key = match at {
                BorrowedPosition::Gained { index } => {
                    use crate::engine::ActivatedAbilityIdentity as Id;
                    let (face, fixed) =
                        txn.activated_origin(member, Id::Gained { index: *index })?;
                    *at = match fixed {
                        Id::Printed { index } => BorrowedPosition::Activated { index },
                        Id::Exception { at } => BorrowedPosition::Exception { at },
                        _ => return Err("missing gained activation origin".into()),
                    };
                    face
                }
                BorrowedPosition::Given { place, .. } => {
                    let (key, origin) = grant_origin(txn, quoted_origin(grant)?)?;
                    if let GrantKey::Static { static_ability, .. } = origin {
                        *place = GivenPlace::Static(static_ability);
                    }
                    key
                }
                BorrowedPosition::Activated { index } | BorrowedPosition::Mana { index }
                    if txn.current(member)?.present_on_battlefield() =>
                {
                    let list = match position {
                        BorrowedPosition::Mana { .. } => AbilityList::Mana,
                        _ => AbilityList::Activated,
                    };
                    let (key, at) = txn
                        .copiable_values(CopiableView::Live(member))?
                        .origin(list, *index)?;
                    *index = at;
                    key
                }
                _ => ValuesKey::of_card(member),
            };
            (key, normalized)
        }
    })
}

/// CR 113.7: the object that granted the live grant `grant`: a static's
/// grantor, or the source of the effect that grants it while it lasts.
pub(in crate::engine) fn grant_source(txn: &RulesTxn, grant: GrantKey) -> Option<ObjectId> {
    if let Some(grantor) = grant.grantor() {
        return Some(*grantor);
    }
    match grant {
        GrantKey::Effect {
            effect: GrantEffect::Resolved { id },
            ..
        } => resolved(txn, id).ok()?.origin.source,
        _ => None,
    }
}

/// Order a published list of grants that already survived layer 6. The
/// timestamp and APNAP rank come from the rules layer. A seat's handle
/// breaks ties only when presenting the surviving abilities (CR 613.7m).
/// Abilities one change borrows keep the order their cards were exiled in.
pub(in crate::engine) fn order_grant_offers<T, H: Ord>(
    txn: &RulesTxn,
    offers: &mut [T],
    grant: impl Fn(&T) -> Option<(GrantKey, H)>,
) {
    if offers.len() < 2 {
        return;
    }
    offers.sort_by_cached_key(|offer| {
        let (key, handle) = grant(offer)?;
        Some(match key {
            GrantKey::Static {
                grantor,
                static_ability,
                change,
                ..
            }
            | GrantKey::Borrowed {
                grantor,
                static_ability,
                change,
                ..
            } => {
                let time = txn.current(grantor).map_or((0, 0), |source| {
                    (source.keyword_timestamp.unwrap_or(0), source.keyword_rank)
                });
                (time, handle, (0, static_ability, change))
            }
            GrantKey::Effect {
                effect,
                step,
                change,
                ..
            } => {
                let time = match effect {
                    GrantEffect::Emblem { timestamp } => timestamp,
                    GrantEffect::Resolved { id } => resolved(txn, id).map_or(0, |e| e.timestamp),
                };
                ((time, 0), handle, (1, step, change))
            }
        })
    });
}

/// CR 113.7a, 113.10a: the activated ability `grant` names in the face
/// `definition` (`crate::query::granted_ability`).
pub(in crate::engine) fn granted_activated(
    definition: &Definition,
    grant: GrantKey,
) -> Result<&ActivatedAbility, String> {
    match crate::query::granted_ability(definition, &grant)? {
        GrantedRef::Activated(ability) => Ok(ability),
        _ => Err("grant names no activated ability".into()),
    }
}

/// CR 113.10a: the programs of the ability `grant` names, of any kind
/// that has one.
pub(in crate::engine) fn granted_programs(
    definition: &Definition,
    grant: GrantKey,
) -> Result<Vec<&SpellProgram>, String> {
    if let Ok(ability) = granted_activated(definition, grant) {
        return Ok(ability.programs().collect());
    }
    Ok(granted_triggered(definition, grant)?.programs().collect())
}

/// CR 113.10, 611.2a: the cast trigger the spell rule of the install
/// step `step` of the face `definition` gives (`Definition::grant_steps`).
fn spell_rule_trigger(
    definition: &Definition,
    step: u32,
) -> Result<&mtg_contracts::TriggeredAbility, String> {
    match definition.grant_steps().get(step as usize) {
        Some((
            _,
            mtg_contracts::kir::Verb::InstallRule {
                rule: Rule::SpellAbility(mtg_contracts::kir::SpellRule { gives, .. }),
                ..
            },
        )) => (gives.trigger()).ok_or_else(|| "spell rule gives no trigger".into()),
        _ => Err("missing spell rule install step".into()),
    }
}

/// CR 113.7a, 113.10a: the triggered ability `grant` names in the face
/// `definition`, as `granted_activated` reads an activation.
pub fn granted_triggered<O, E>(
    definition: &Definition,
    grant: GrantedAbilityId<O, E>,
) -> Result<&mtg_contracts::TriggeredAbility, String> {
    let GrantedAbilityId::Static {
        static_ability,
        change,
        ..
    } = grant
    else {
        if let GrantedAbilityId::Effect {
            step, change: 0, ..
        } = grant
            && let Ok(ability) = spell_rule_trigger(definition, step)
        {
            return Ok(ability);
        }
        return match crate::query::granted_ability(definition, &grant)? {
            GrantedRef::Triggered(ability) => Ok(ability),
            _ => Err("grant names no triggered ability".into()),
        };
    };
    let static_ability = definition
        .static_abilities
        .get(static_ability as usize)
        .ok_or("missing granting static")?;
    static_granted_triggered(static_ability, change)
        .ok_or_else(|| "grant names no triggered ability".into())
}

/// The ability a static grant names: a quoted triggered grant at its
/// change, or a spell's cast trigger (`Rule::SpellAbility`), whose
/// only grant is change 0.
fn static_granted_triggered(
    static_ability: &mtg_contracts::StaticAbility,
    change: u32,
) -> Option<&mtg_contracts::TriggeredAbility> {
    match &static_ability.effect {
        mtg_contracts::kir::StaticEffect::Continuous(mtg_contracts::kir::Lasting {
            changes,
            ..
        }) => match changes.get(change as usize) {
            Some(Change::GrantAbility {
                ability: GrantedAbility::Triggered(ability),
            }) => Some(ability),
            _ => None,
        },
        mtg_contracts::kir::StaticEffect::Rule {
            rule: Rule::SpellAbility(grant),
            ..
        } if change == 0 => grant.gives.trigger(),
        _ => None,
    }
}
