//! CR 608.2h, 611.2c: what an installed replacement effect's names meant as
//! an instruction created it. The effect acts on those incarnations and
//! players however the state changes later (CR 400.7).
use super::*;
use mtg_contracts::kir::{
    Past, PickedValue, PlayerExpr, Pred, Ref, ReplacedEvent, Replacement, ReplacementUses, SetExpr,
    StepRole, ZoneExpr,
};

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
    /// CR 607.2d, 608.2c-d: a chosen value.
    Value {
        value: PickedValue,
    },
}

/// One entry for each name (`Replacement::named`, `ReplacedEvent::named`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Bindings(Vec<Binding>);

impl Bindings {
    pub(in crate::engine) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// CR 609.7a: a chosen permanent spell goes on as `permanent`. Whether
    /// one of these was `spell`.
    pub(in crate::engine) fn carry(&mut self, spell: ObjectId, permanent: ObjectId) -> bool {
        let mut carried = false;
        for binding in &mut self.0 {
            if let (Ref::BoundVar { .. }, Bound::Objects { objects }) =
                (binding.of, &mut binding.to)
                && let Some(chosen) = objects.iter_mut().find(|id| **id == spell)
            {
                *chosen = permanent;
                carried = true;
            }
        }
        carried
    }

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
            Some(Bound::Value { .. }) | None => false,
        }
    }

    /// The player `of` was.
    pub(in crate::engine) fn player(&self, of: &Ref) -> Option<PlayerId> {
        match self.get(of) {
            Some(Bound::One {
                entity: TargetEntity::Player { player },
            }) => Some(*player),
            _ => None,
        }
    }

    /// `is` with the chosen values in the place of what reads them.
    pub(in crate::engine) fn told(&self, is: &Pred) -> Pred {
        let read = &mut |of: &Ref| {
            Ok::<_, std::convert::Infallible>(Some(match self.get(of) {
                Some(Bound::Value { value }) => Some(value.clone()),
                _ => None,
            }))
        };
        is.answered(read).unwrap_or_else(|never| match never {})
    }

    /// The one player `who` was, if it names one.
    pub(in crate::engine) fn recipient(&self, who: &PlayerExpr) -> Option<PlayerId> {
        match who {
            PlayerExpr::Is { who } => self.player(who),
            _ => None,
        }
    }

    /// The incarnations bound, in order, whose handles the effect captures.
    pub(in crate::engine) fn objects(&self) -> Vec<ObjectId> {
        let mut objects = vec![];
        for binding in &self.0 {
            match &binding.to {
                Bound::One {
                    entity: TargetEntity::Object { object },
                } => objects.push(*object),
                Bound::One { .. } | Bound::Value { .. } => {}
                Bound::Objects { objects: each } => objects.extend(each),
            }
        }
        objects
    }

    pub(in crate::engine) fn iter(&self) -> impl Iterator<Item = &Binding> {
        self.0.iter()
    }

    /// Whether these bind exactly `named`, in its order.
    pub(in crate::engine) fn cover(&self, named: &[Ref]) -> bool {
        named.iter().eq(self.0.iter().map(|binding| &binding.of))
    }
}

/// CR 608.2b, 611.2c, 701.19a: `replacement` as the resolving instruction
/// installs it: nothing when something it names is an illegal target or is
/// gone, or an earlier instruction affected nothing. A set of permanents to
/// be destroyed gives each its own effect (CR 615.11).
pub(in crate::engine) fn installed(
    txn: &RulesTxn,
    frame: &Resolving,
    task: Option<&crate::engine::kir::Task>,
    replacement: &Replacement,
) -> Result<Vec<ResolvedEffectKind>, String> {
    if let Some(filter) = replacement.each_destroyed() {
        let destroyed = SetExpr::Matching {
            zone: ZoneExpr::Battlefield,
            filter: filter.clone(),
        };
        let members = txn.kernel_set(frame, &destroyed)?;
        let replacement = replacement.for_recipient();
        let effects = members.into_iter().map(|object| {
            let entity = TargetEntity::Object { object };
            effect(
                &replacement,
                vec![Binding {
                    of: Ref::Recipient,
                    to: Bound::One { entity },
                }],
            )
        });
        return Ok(effects.collect());
    }
    let bound = bind(txn, frame, task, replacement.named(), &replacement.event)?;
    Ok((bound.into_iter())
        .map(|Bindings(bound)| effect(replacement, bound))
        .collect())
}

fn effect(replacement: &Replacement, bound: Vec<Binding>) -> ResolvedEffectKind {
    ResolvedEffectKind::Replacement {
        remaining: match &replacement.uses {
            ReplacementUses::Amount { amount } => Some(amount.clone()),
            ReplacementUses::Each | ReplacementUses::Next => None,
        },
        replacement: Box::new(replacement.clone()),
        bound: Bindings(bound),
    }
}

/// What the names of an effect on `event` mean as the instruction is
/// performed.
pub(in crate::engine) fn bind(
    txn: &RulesTxn,
    frame: &Resolving,
    task: Option<&crate::engine::kir::Task>,
    named: Vec<Ref>,
    event: &ReplacedEvent,
) -> Result<Option<Bindings>, String> {
    let entry = txn.entry(frame.stack_id)?;
    // Only a permanent can be destroyed or leave the battlefield.
    let departs = matches!(
        event,
        ReplacedEvent::Destroy { .. } | ReplacedEvent::Move { .. }
    );
    let mut bound = vec![];
    for of in named {
        let entity = match of {
            Ref::Past {
                of: Past::Step { id },
                role: StepRole::Objects,
                ..
            } => {
                // CR 120.8, 400.7: what the instruction did after every
                // replacement, never what it intended or a later incarnation.
                let task = task.ok_or("missing instruction sequence")?;
                let objects = if departs {
                    let permanents = SetExpr::Past {
                        of: Past::Step { id },
                        reached: Some(ZoneExpr::Battlefield),
                        filter: Pred::default(),
                    };
                    txn.control_objects(task, &permanents)?
                } else {
                    txn.kept_objects(task, id)?
                };
                if objects.is_empty() {
                    return Ok(None);
                }
                bound.push(Binding {
                    of,
                    to: Bound::Objects { objects },
                });
                continue;
            }
            Ref::Target { slot, member } => {
                match frame.legal_entity(entry, TargetUse { slot, member }) {
                    Some(target) => target,
                    None => return Ok(None),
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
            // CR 400.7: the permanent the trigger's event names.
            Ref::EventObject { role } => {
                match entry.kind.event_binding()?.live_object(txn, role)? {
                    Some(object) => TargetEntity::Object { object },
                    None => return Ok(None),
                }
            }
            Ref::EventPlayer { role } => TargetEntity::Player {
                player: (entry.kind.event_binding()?.role_player(role))
                    .ok_or("missing event player")?,
            },
            // CR 609.7a: what a player chose as the effect is created.
            Ref::BoundVar { .. } => {
                let task = task.ok_or("missing instruction sequence")?;
                let pool = SetExpr::Pool { pool: of };
                let mut objects = txn.control_objects(task, &pool)?;
                let [chosen] = objects.as_slice() else {
                    return Ok(None);
                };
                // Its card stood for what the stack still refers to.
                let sources = txn.damage_sources(&Pred::default(), entry.controller)?;
                let departed = sources.get(chosen).cloned();
                objects.extend(departed.unwrap_or_default());
                bound.push(Binding {
                    of,
                    to: Bound::Objects { objects },
                });
                continue;
            }
            Ref::Answer { .. } => {
                let value = txn.value_in_frame(frame, task, &of)?;
                match (value, of.answer_link()) {
                    (Some(value), _) => {
                        bound.push(Binding {
                            of,
                            to: Bound::Value { value },
                        });
                        continue;
                    }
                    (None, Some(link)) => match txn.source_facts(entry)?.kept().player(link) {
                        Some(player) => TargetEntity::Player { player },
                        None => return Ok(None),
                    },
                    (None, None) => return Ok(None),
                }
            }
            _ => return Err("unchecked name in an installed replacement".into()),
        };
        if let TargetEntity::Object { object } = entity
            && departs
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
    Ok(Some(Bindings(bound)))
}
