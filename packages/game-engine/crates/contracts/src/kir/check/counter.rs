//! Stack verbs: counter, copy or retarget a spell or ability (CR 701.6,
//! 707.10, 115.7); counter payments; and regeneration (CR 701.19), which
//! protects a battlefield incarnation from destruction.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

pub(super) struct Stack;

impl VerbDesc for Stack {
    fn operands(&self, walk: &mut Walk<'_, '_>, verb: &Verb) -> Result<(), KirError> {
        match verb {
            Verb::CopyStackObject {
                what,
                copier,
                count,
                ..
            } => {
                walk.stack_operand(what)?;
                walk.control_player(copier, true)?;
                walk.amount(count)
            }
            Verb::RetargetStackObject { what, .. } | Verb::Counter { what, .. } => {
                walk.stack_operand(what)
            }
            _ => foreign(verb),
        }
    }

    fn audit(
        &self,
        walk: &Walk<'_, '_>,
        verb: &Verb,
        evaluated: Option<(&'static VerbSignature, Evaluated<'_>)>,
    ) -> Result<Tiers, KirError> {
        if let Some((_, operands)) = evaluated {
            let Evaluated::Counter { what, to, only } = operands else {
                foreign(verb)
            };
            walk.audit_counter(what)?;
            audit_countered(to, only)?;
            return Ok(Tiers::EXECUTES);
        }
        match verb {
            Verb::CopyStackObject { what, count, .. } => {
                // CR 707.10: a spell or an ability on the stack.
                if walk.stack_operand_place(what)?.is_none() {
                    return unaudited("stack object copy requires a bound stack object");
                }
                walk.counts(Read::Copies, count)
            }
            // CR 115.7: a spell's or ability's effect changes the targets of
            // a spell or ability on the stack; "with a single target" names
            // ChangeAll.
            Verb::RetargetStackObject { what, mode } => {
                if matches!(what, Ref::Target { .. })
                    && walk.stack_operand_place(what)?.is_some_and(|holds| {
                        holds.chosen
                            == match mode {
                                RetargetMode::ChooseNew => None,
                                RetargetMode::ChangeAll => Some(1),
                            }
                    })
                {
                    Ok(())
                } else {
                    unaudited("retarget:operand")
                }
            }
            _ => foreign(verb),
        }?;
        Ok(Tiers::EXECUTES)
    }

    fn nested(&self, _walk: &Walk<'_, '_>, verb: &Verb) -> Result<(), KirError> {
        match verb {
            Verb::CopyStackObject { .. } => Ok(()),
            _ => nested_default(verb),
        }
    }

    fn capabilities(&self, verb: &Verb, out: &mut BTreeSet<Capability>) {
        match verb {
            Verb::Counter { .. } => {
                out.insert(Capability::CounterStackObjectV1);
            }
            Verb::RetargetStackObject { .. } => {
                out.insert(Capability::RetargetStackObjectV1);
            }
            Verb::CopyStackObject { .. } => {}
            _ => foreign(verb),
        }
    }
}

/// CR 701.6a, 614.6: where a countered spell goes instead, one of its owner's
/// zones or exile, and what is said of the spells that do.
fn audit_countered(to: Option<&Destination>, only: Option<&Pred>) -> Result<(), KirError> {
    let goes = match to {
        None => only.is_none(),
        Some(Destination::Exile {
            counters,
            face_down,
        }) => counters.is_empty() && !face_down,
        Some(Destination::OwnerHand) => true,
        Some(Destination::Library { at, order }) => {
            *order == LibraryOrder::Owner && matches!(at, LibraryPlace::Top | LibraryPlace::Bottom)
        }
        Some(_) => false,
    };
    if goes && only.is_none_or(|is| Acting::Spell.reads(is)) {
        Ok(())
    } else {
        unaudited("countered spell destination")
    }
}

impl Walk<'_, '_> {
    /// CR 201.5, 112.1: the source in a spell's stack operand names
    /// that invocation. Other source references remain ordinary objects.
    pub(super) fn stack_operand_place(&self, what: &Ref) -> Result<Option<StackPlace>, KirError> {
        Ok(match what {
            Ref::Source if self.env.context == Context::Spell => Some(StackPlace::SPELLS),
            Ref::Target { slot, .. } => self.target(*slot)?.stack(),
            Ref::EventStackObject if self.cast_stack_event() => Some(StackPlace::SPELLS),
            Ref::EventStackObject if self.targeting_event() => Some(StackPlace::ALL),
            _ => None,
        })
    }

    fn stack_operand(&mut self, what: &Ref) -> Result<(), KirError> {
        if !self.scan && *what == Ref::Source && self.env.context == Context::Spell {
            return Ok(());
        }
        self.expect(what, &[RefKind::StackObject], "stack object")
            .map(drop)
    }

    pub(super) fn audit_counter(&self, what: &Ref) -> Result<(), KirError> {
        // This action needs a stack identity of any class (CR 701.6).
        // CR 702.21a: the targeting event need not announce a target.
        if self.stack_operand_place(what)?.is_some() {
            Ok(())
        } else {
            unaudited("counter target domain")
        }
    }

    pub(super) fn audit_regenerate(&self, what: &Ref) -> Result<(), KirError> {
        let named = match what {
            Ref::Source => self.env.context != Context::Spell,
            // CR 301.5f, 303.4m, 701.19: "regenerate enchanted creature".
            Ref::AttachedTo => true,
            Ref::Target { slot, .. } => self.permanent_target(*slot)?,
            // CR 400.7: the permanent the trigger's event names.
            Ref::EventObject { role } => self
                .env
                .event
                .is_some_and(|event| event.supplies_battlefield_object(*role)),
            _ => false,
        };
        if named {
            Ok(())
        } else {
            unaudited("regeneration recipient")
        }
    }
}
