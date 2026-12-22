//! CR 608.2h, 611.2c: what an installed replacement effect's names meant as
//! an instruction created it. The effect acts on those incarnations and
//! players however the state changes later (CR 400.7).
use super::*;
use mtg_contracts::kir::{Ref, Replacement, ReplacementUses, StepRole};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Binding {
    pub of: Ref,
    pub to: Bound,
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "bound", rename_all = "snake_case", deny_unknown_fields)]
pub enum Bound {
    One {
        entity: TargetEntity,
    },
    /// The objects an earlier instruction affected.
    Objects {
        objects: Vec<ObjectId>,
    },
}

impl Binding {
    pub(in crate::engine) fn object(&self) -> bool {
        !matches!(
            self.to,
            Bound::One {
                entity: TargetEntity::Player { .. }
            }
        )
    }
}

/// One entry for each of the record's names (`Replacement::named`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Bindings(Vec<Binding>);

impl Bindings {
    pub(in crate::engine) fn get(&self, of: &Ref) -> Option<&Bound> {
        self.0
            .iter()
            .find(|binding| binding.of == *of)
            .map(|binding| &binding.to)
    }

    /// Whether `of` was `object`, or one of its objects was.
    pub(in crate::engine) fn names(&self, of: &Ref, object: ObjectId) -> bool {
        match self.get(of) {
            Some(Bound::One { entity }) => *entity == TargetEntity::Object { object },
            Some(Bound::Objects { objects }) => objects.contains(&object),
            None => false,
        }
    }

    /// The incarnations bound, whose handles the effect captures.
    pub(in crate::engine) fn objects(&self) -> EffectObjects<'_> {
        self.0
            .iter()
            .find_map(|binding| match &binding.to {
                Bound::One {
                    entity: TargetEntity::Object { object },
                } => Some(EffectObjects::One(*object)),
                Bound::One { .. } => None,
                Bound::Objects { objects } => Some(EffectObjects::Each(objects)),
            })
            .unwrap_or(EffectObjects::None)
    }

    pub(in crate::engine) fn iter(&self) -> impl Iterator<Item = &Binding> {
        self.0.iter()
    }

    /// Whether these bind exactly what `replacement` names, in its order.
    pub(in crate::engine) fn cover(&self, replacement: &Replacement) -> bool {
        replacement
            .named()
            .iter()
            .eq(self.0.iter().map(|binding| &binding.of))
    }
}

/// CR 608.2b, 611.2c, 701.19a: `replacement` as the resolving instruction
/// installs it, or none when something it names is an illegal target or is
/// gone, or an earlier instruction affected nothing.
pub(in crate::engine) fn installed(
    txn: &RulesTxn,
    frame: &Resolving,
    task: Option<&crate::engine::kir::Task>,
    replacement: &Replacement,
) -> Result<Option<ResolvedEffectKind>, String> {
    let entry = txn.entry(frame.stack_id)?;
    let damage = matches!(replacement.event, ReplacedEvent::Damage(_));
    let mut bound = vec![];
    for of in replacement.named() {
        let entity = match of {
            Ref::StepResult {
                step,
                role: StepRole::Objects,
            } => {
                // CR 120.8, 400.7: what the instruction did after every
                // replacement, never what it intended or a later incarnation.
                let objects =
                    txn.step_objects(task.ok_or("missing instruction sequence")?, step)?;
                if objects.is_empty() {
                    return Ok(None);
                }
                bound.push(Binding {
                    of,
                    to: Bound::Objects { objects },
                });
                continue;
            }
            Ref::Target { slot } => {
                if frame.legal_targets.get(slot as usize) != Some(&true) {
                    return Ok(None);
                }
                if damage {
                    txn.directed_damage_target(entry, slot)?
                } else {
                    TargetEntity::Object {
                        object: *txn
                            .bound_object_target(entry, slot as usize)
                            .ok_or("missing replacement target")?,
                    }
                }
            }
            Ref::Source => TargetEntity::Object {
                object: entry.source_id()?,
            },
            Ref::AttachedTo => match txn.source_host(entry)? {
                Some(object) => TargetEntity::Object { object },
                None => return Ok(None),
            },
            Ref::Controller { .. } => TargetEntity::Player {
                player: entry.controller,
            },
            _ => return Err("unchecked name in an installed replacement".into()),
        };
        // Only a permanent can be destroyed or leave the battlefield.
        if let TargetEntity::Object { object } = entity
            && !damage
            && !txn
                .current(object)
                .is_ok_and(Object::present_on_battlefield)
        {
            return Ok(None);
        }
        bound.push(Binding {
            of,
            to: Bound::One { entity },
        });
    }
    Ok(Some(ResolvedEffectKind::Replacement {
        remaining: match &replacement.uses {
            ReplacementUses::Amount { amount } => Some(amount.clone()),
            ReplacementUses::Each | ReplacementUses::Next => None,
        },
        replacement: Box::new(replacement.clone()),
        bound: Bindings(bound),
    }))
}
