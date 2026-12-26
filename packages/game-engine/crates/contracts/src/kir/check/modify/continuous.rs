//! Resolving continuous effects: characteristic, type, control, copy and keyword changes.
use std::collections::BTreeSet;

use crate::kir::check::{KirError, Read, Tiers, Walk, kind, scope, unaudited};
use crate::kir::lasting::{Holder, Holders, Lasts};
use crate::kir::{
    Change, ChangeOp, ColorsValue, Context, CopyException, EventObjectRole, EventPattern,
    GrantedAbility, Past, PlayerExpr, ProtectionFrom, Ref, RefKind, SetExpr, SubtypeFamily,
    SubtypesValue, Until, ValueKind, ZoneExpr,
};
use crate::{Capability, TargetRoute, kir::StackPlace};

use super::grant_capabilities;

impl Walk<'_, '_> {
    /// The operands of one change of a resolving continuous effect; its
    /// values are read by [`Change::admitted`].
    pub(super) fn resolving_change(&mut self, change: &Change) -> Result<(), KirError> {
        match change {
            Change::PowerToughness { power, toughness } => self.per_recipient(|walk| {
                walk.amount(power)?;
                walk.amount(toughness)
            }),
            Change::SetPowerToughness { power, toughness } => {
                for amount in [power, toughness].into_iter().flatten() {
                    self.amount(amount)?;
                }
                Ok(())
            }
            // CR 105.4, 608.2d: colors an enclosing decided choice named.
            Change::Protection {
                from: ProtectionFrom::ChosenColors(of),
                ..
            }
            | Change::Colors {
                colors: ColorsValue::Chosen { of },
                ..
            } => self
                .expect(of, &[RefKind::Value(ValueKind::Colors)], "chosen colors")
                .map(drop),
            // CR 608.2d, 702.16a: the quality an enclosing decided choice named.
            Change::Protection {
                from: ProtectionFrom::Qualities(qualities),
                ..
            } => {
                let mut read = vec![];
                qualities.iter().for_each(|q| q.answers_read(&mut read));
                (read.iter()).try_for_each(|(of, what)| {
                    self.expect(of, &[RefKind::Value(*what)], "chosen quality")
                        .map(drop)
                })
            }
            // CR 205.3d, 608.2d: a type of the family it joins, named by
            // the decided choice around the effect.
            Change::Subtypes {
                family,
                subtypes: SubtypesValue::Chosen { of },
                ..
            } => {
                let kind = match family {
                    SubtypeFamily::Creature => ValueKind::CreatureType,
                    SubtypeFamily::Land => ValueKind::LandType,
                    SubtypeFamily::Artifact => return scope("chosen artifact type"),
                };
                self.expect(of, &[RefKind::Value(kind)], "chosen subtype")
                    .map(drop)
            }
            // CR 108.3, 611.2c: each member's owner; audited with the verb.
            Change::Controller {
                player:
                    PlayerExpr::OwnerOf {
                        object: Ref::Recipient,
                    },
            } => Ok(()),
            Change::Controller { player } => self.player(player),
            Change::Copy { of, exceptions } => {
                self.expect(of, &[RefKind::Object, RefKind::Pool], "copied permanent")?;
                if self.scan {
                    return Ok(());
                }
                self.copied_original(of)?;
                for exception in exceptions {
                    match exception {
                        // CR 707.9a, 602.1: "this ability" names a printed
                        // activated ability resolving from its source's
                        // values; a granted, triggered, delayed or
                        // reflexive one is refused.
                        CopyException::ThisAbility {} => {
                            if self.env.context != Context::Activated
                                || self.env.granted
                                || self.nested_trigger
                            {
                                return kind(
                                    "copy exception: this ability outside a printed activated ability",
                                );
                            }
                        }
                        // CR 707.9b: a changed characteristic joins the
                        // copy's copiable values, as an entry copy's does.
                        _ if exception.valid_change() => {}
                        _ => return kind("copy exception: invalid characteristic change"),
                    }
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }

    /// CR 611.2a-c, 613: one resolving continuous effect. [`Until::admits`]
    /// says how long it can last and [`Change::admitted`] which changes it
    /// can have; each change then keeps its own rule for whom it reaches.
    pub(super) fn audit_continuous(
        &self,
        what: &SetExpr,
        changes: &[Change],
        until: &Until,
    ) -> Result<Tiers, KirError> {
        self.audit_continuous_source(what)?;
        if repeated(changes) {
            return unaudited("repeated continuous change");
        }
        if !until.admits(&Lasts::Changes { what, changes }) {
            return unaudited(match changes {
                [Change::Controller { .. }] => "gain control duration",
                [
                    Change::PowerToughness { .. }
                    | Change::MultiplyPowerToughness { .. }
                    | Change::SwitchPowerToughness,
                ] => "pump duration",
                _ if changes.iter().all(Change::grants) => "keyword grant duration",
                _ => "characteristic setter values or duration",
            });
        }
        // CR 500.5a, 511.2: an effect "until end of combat" ends as its
        // combat phase ends. It is made only where the program runs inside
        // a combat phase, so it ends as that combat phase ends.
        if *until == Until::EndOfCombat && !self.env.in_combat {
            return unaudited("end of combat outside a combat phase");
        }
        let grants = changes.iter().all(Change::grants);
        if let Until::AsLongAs { cond } = until {
            self.audit_as_long_as(cond, self.single_recipient(what))?;
        }
        let bound = matches!(
            what,
            SetExpr::Pool {
                pool: Ref::BoundVar { .. }
            }
        );
        let to = self.captured(what, bound)?;
        if let Some(change) = changes.iter().find(|c| !c.admitted(changes, &to)) {
            return refused(change, grants, to.holder);
        }
        // CR 608.2c, 701.47a: each member of a bound pool (Amass's Army)
        // gains creature subtypes for as long as it remains.
        if bound {
            return match changes {
                [
                    Change::Subtypes {
                        op: ChangeOp::Add,
                        family: SubtypeFamily::Creature,
                        ..
                    },
                ] => Ok(Tiers::EXECUTES),
                [change]
                    if change.grants_unquoted()
                        && self.counted_permanents(what)
                        && matches!(until, Until::EndOfTurn | Until::ControllerNextTurn) =>
                {
                    Ok(Tiers::EXECUTES)
                }
                _ => unaudited("bound characteristic setter type or duration"),
            };
        }
        if grants {
            return self.audit_temporary_grant(what, changes);
        }
        let mut tiers = Tiers::ALL;
        for change in changes {
            tiers = tiers.meet(match change {
                Change::Controller { player } => {
                    self.audit_gain_control(what, player, until)?;
                    Tiers::EXECUTES
                }
                // CR 611.2a, 800.4m: a pump that outlives its turn is
                // reviewed for execution only.
                Change::PowerToughness { power, toughness } => {
                    let tiers = self.audit_pump(what, power, toughness)?;
                    match until {
                        Until::EndOfTurn => tiers,
                        _ => tiers.meet(Tiers::EXECUTES),
                    }
                }
                Change::MultiplyPowerToughness { .. } => self.counted_pump_recipient(what)?,
                Change::SwitchPowerToughness => {
                    self.audit_switch(what)?;
                    Tiers::EXECUTES
                }
                change => {
                    self.audit_characteristic(what, change, until)?;
                    Tiers::EXECUTES
                }
            });
        }
        Ok(tiers)
    }

    /// What a resolving effect captures, as [`Change::admitted`] asks
    /// about it.
    fn captured(&self, what: &SetExpr, bound: bool) -> Result<Holders<'_>, KirError> {
        let holder = match what {
            SetExpr::Past {
                of: Past::Step { .. },
                reached: Some(ZoneExpr::Exile),
                ..
            } => Holder::Exiled,
            _ if self.spell_target(what)? => Holder::Spell,
            _ => Holder::Captured,
        };
        let (creature, vehicle) = match what {
            SetExpr::One {
                object: Ref::Target { slot, .. },
            } => (self.creature_target(*slot)?, self.vehicle_target(*slot)?),
            SetExpr::Matching { filter, .. } => (false, filter.only_vehicles()),
            _ => (bound, false),
        };
        // CR 208.3, 301.7b: an ability's own source, or an announced
        // Vehicle, becomes an artifact creature with its printed stats.
        let own = matches!(self.env.context, Context::Activated | Context::Triggered)
            && match what {
                SetExpr::One {
                    object: Ref::Source,
                } => true,
                SetExpr::One {
                    object: Ref::EventObject { role },
                } => {
                    *role == EventObjectRole::Entered
                        && (self.env.event).is_some_and(|e| *e == EventPattern::self_enters())
                }
                _ => false,
            };
        Ok(Holders {
            creature,
            printed_stats: own || vehicle,
            ..Holders::resolved(holder)
        })
    }

    /// CR 611.2c, 400.7a: an effect that captures at most one recipient: one
    /// named object, the one spell a single resolution cast put onto the
    /// stack (and the permanent it becomes), or what a step that acts on one
    /// object put onto the battlefield.
    fn single_recipient(&self, what: &SetExpr) -> bool {
        match what {
            SetExpr::One { .. }
            | SetExpr::Past {
                of: Past::Step { .. },
                reached: Some(ZoneExpr::Stack),
                ..
            } => true,
            set => set.kept_id().is_some_and(|id| self.kept_one(id)),
        }
    }

    fn audit_gain_control(
        &self,
        what: &SetExpr,
        controller: &PlayerExpr,
        until: &Until,
    ) -> Result<(), KirError> {
        if *controller != PlayerExpr::you(self.env.context)
            && !matches!(controller, PlayerExpr::Is { who: Ref::Target { slot, .. } }
                if self.target(*slot)?.is_player())
            // CR 608.2c: the player an enclosing per-player step binds.
            && !matches!(controller, PlayerExpr::Is { who: Ref::BoundVar { id } }
                if self.bound_player(*id))
            // CR 108.3: each battlefield member's owner ("each player gains
            // control of all creatures they own").
            && !(matches!(controller, PlayerExpr::OwnerOf { object: Ref::Recipient })
                && matches!(what, SetExpr::Matching { zone: ZoneExpr::Battlefield, .. })
                && *until == Until::Indefinite)
            // CR 608.2h: one player the event or an object names, as it is
            // or as it last existed.
            && !(controller.names_one()
                && !matches!(controller, PlayerExpr::Is { who: Ref::Target { .. } | Ref::BoundVar { .. } })
                && self.names(controller).is_ok())
        {
            return unaudited("gain control recipient");
        }
        // CR 603.7c, 611.2c: a delayed ability can fix control on the
        // battlefield incarnation proved by its creator's event.
        match what {
            what if self.earlier_permanents(what) => Ok(()),
            _ => self.audit_continuous_objects(what),
        }
    }

    /// CR 611.2c-d, 613.1d-f, 613.4b: the recipients of a change to
    /// characteristics other than a signed power/toughness change.
    fn audit_characteristic(
        &self,
        what: &SetExpr,
        change: &Change,
        until: &Until,
    ) -> Result<(), KirError> {
        // A copy effect's shape is checked with its verb (CR 707.2, 613.2a).
        if let Change::SetPowerToughness { power, toughness } = change {
            for value in power.iter().chain(toughness) {
                self.counts(Read::SIGNED, value)?;
            }
        }
        if self.spell_target(what)? {
            // CR 611.2c, 400.7a: a colour set on a spell lasts while it is on
            // the stack and carries to the permanent it becomes; a later
            // zone change ends it (CR 400.7).
            return match until {
                Until::AsLongAs { .. } => unaudited("characteristic setter on a spell"),
                _ => Ok(()),
            };
        }
        self.audit_continuous_objects(what)
    }

    /// CR 611.2e: fixed characteristics applied with a creature card's
    /// entry. The move checks the slot. No change reads a second object.
    pub(in crate::kir::check) fn entry_changes(
        &mut self,
        changes: &[Change],
    ) -> Result<(), KirError> {
        let to = Holders {
            creature: true,
            ..Holders::resolved(Holder::Entering)
        };
        if repeated(changes) || !changes.iter().all(|c| c.admitted(changes, &to)) {
            return unaudited("unsupported or repeated entry characteristic");
        }
        changes.iter().try_for_each(|c| self.resolving_change(c))
    }

    /// An announced spell, or a spell or permanent (CR 109.2-b).
    fn spell_target(&self, what: &SetExpr) -> Result<bool, KirError> {
        let SetExpr::One {
            object: Ref::Target { slot, .. },
        } = what
        else {
            return Ok(false);
        };
        let target = self.target(*slot)?;
        Ok(match target.stack() {
            Some(holds) => holds == StackPlace::SPELLS,
            None => target.route() == Some(TargetRoute::StackOrBattlefield),
        })
    }

    /// CR 611.2c, 613.1f, 514.2: admitted keywords, for as long as
    /// [`Until::admits`] says, on the
    /// source of an ability that functions on the battlefield (the
    /// incarnation it names, CR 400.7), one announced permanent, the
    /// source's host, a trigger's permanent or a checked board set.
    /// The keyword's own rules govern its operation (CR 702).
    fn audit_temporary_grant(&self, what: &SetExpr, changes: &[Change]) -> Result<Tiers, KirError> {
        // CR 113.6, 611.2c, 702.62a: a live exiled result.
        if matches!(
            what,
            SetExpr::Past {
                of: Past::Step { .. },
                reached: Some(ZoneExpr::Exile),
                ..
            }
        ) {
            return Ok(Tiers::EXECUTES);
        }
        match what {
            SetExpr::One {
                object: Ref::Source,
            } => self.audit_continuous_source(what).map(|()| Tiers::EXECUTES),
            SetExpr::One {
                object: Ref::Target { slot, .. },
            } if self.permanent_target(*slot)? => Ok(Tiers::EXECUTES),
            // CR 301.5f, 303.4m: the source's host.
            SetExpr::One {
                object: Ref::AttachedTo,
            } => Ok(Tiers::EXECUTES),
            // CR 702.122b: quoted abilities remain restricted to the
            // permanent whose ability was paid for.
            SetExpr::One {
                object: Ref::EventObject { role },
            } if !changes.iter().any(Change::grants_ability)
                || *role == EventObjectRole::AbilitySource =>
            {
                self.audit_continuous_event_object(*role)
            }
            // CR 608.2b: each announced permanent still legal as the effect
            // begins ("each gain double strike").
            SetExpr::Targets { slots } => {
                self.battlefield_target_set(slots).map(|()| Tiers::EXECUTES)
            }
            SetExpr::Matching {
                zone: ZoneExpr::Battlefield,
                filter,
            } => {
                self.reads(&ZoneExpr::Battlefield, filter)?;
                Ok(Tiers::EXECUTES)
            }
            // CR 611.2c, 608.2c: "they" is the set an earlier step of this
            // sequence acted on, every member a battlefield incarnation.
            // The reference walk proves the step dominates.
            what if self.earlier_permanents(what) => Ok(Tiers::EXECUTES),
            // CR 603.2c: the permanents of a "one or more" event.
            SetExpr::Past {
                of: Past::Event { role },
                ..
            } if *role != EventObjectRole::ZoneChangeSuccessor => {
                self.event_members(*role).map(|()| Tiers::EXECUTES)
            }
            // CR 400.7h, 400.7a: the spells an earlier resolution cast of
            // this sequence put onto the stack, and the permanents each
            // becomes.
            SetExpr::Past {
                of: Past::Step { .. },
                reached: Some(ZoneExpr::Stack),
                ..
            } => Ok(Tiers::EXECUTES),
            _ => unaudited("keyword grant targets"),
        }
    }

    pub(super) fn audit_continuous_objects(&self, what: &SetExpr) -> Result<(), KirError> {
        self.audit_continuous_source(what)?;
        match what {
            SetExpr::One {
                object: Ref::Source | Ref::AttachedTo,
            } => Ok(()),
            // CR 400.7, 611.2c: every trigger alternative must name a
            // battlefield incarnation. Resolution captures it only if still live.
            SetExpr::One {
                object: Ref::EventObject { role },
            } if self.scan
                || self
                    .env
                    .event
                    .is_some_and(|event| event.supplies_battlefield_object(*role)) =>
            {
                Ok(())
            }
            SetExpr::One {
                object: Ref::Target { slot, .. },
            } if self.permanent_target(*slot)? => Ok(()),
            // CR 608.2b: each announced permanent still legal as the effect
            // begins.
            SetExpr::Targets { slots } => self.battlefield_target_set(slots),
            SetExpr::Matching {
                zone: ZoneExpr::Battlefield,
                filter,
            } => self.reads(&ZoneExpr::Battlefield, filter),
            // CR 608.2c, 611.2c: what an earlier step acted on or put there.
            what if self.earlier_permanents(what) => Ok(()),
            what if self.chosen_permanents(what) => Ok(()),
            // One permanent an enclosing choice or loop took.
            SetExpr::One {
                object: Ref::BoundVar { id },
            } if (self.permanent_choices.iter()).any(|(var, _, single)| var == id && *single) => {
                Ok(())
            }
            _ => unaudited("continuous effect objects"),
        }
    }
}

/// Whether two changes of one effect are of one kind; quoted abilities,
/// supertypes and families of subtypes may differ.
fn repeated(changes: &[Change]) -> bool {
    let same = |a: &Change, b: &Change| match (a, b) {
        (Change::Protection { .. }, Change::Protection { .. })
        | (Change::GrantAbility { .. }, Change::GrantAbility { .. }) => a == b,
        (Change::Subtypes { family: a, .. }, Change::Subtypes { family: b, .. }) => a == b,
        (Change::AddSupertype { .. }, Change::AddSupertype { .. })
        | (Change::RemoveSupertype { .. }, Change::RemoveSupertype { .. }) => a == b,
        _ => std::mem::discriminant(a) == std::mem::discriminant(b),
    };
    (changes.iter().enumerate()).any(|(i, c)| changes[..i].iter().any(|d| same(c, d)))
}

/// Why [`Change::admitted`] refused a change of a resolving effect.
fn refused<T>(change: &Change, grants: bool, holder: Holder) -> Result<T, KirError> {
    match change {
        Change::GrantAbility { .. } | Change::AbilitiesOf { .. } => kind("resolving ability grant"),
        Change::AddSupertype { .. }
        | Change::RemoveSupertype { .. }
        | Change::SetCardTypes { .. }
        | Change::RemoveCardTypes { .. }
        | Change::Subtypes {
            family: SubtypeFamily::Land,
            ..
        } => kind("resolving type replacement"),
        _ => unaudited(match holder {
            Holder::Exiled => "exiled card keywords",
            Holder::Spell => "characteristic setter on a spell",
            _ if grants => "keyword grant targets",
            _ => "characteristic setter values or duration",
        }),
    }
}

/// CR 613.4c: a targeted pump names the temporary P/T surface and a
/// board-wide pump the reviewed wipe surface; a pump that reads a value as
/// it begins names resolved characteristics. The source pump is named by
/// its complete ability (`Definition::requirements`). CR 613.1b: a control
/// change; CR 613.1d-f, 613.4b: a characteristic setter. CR 613.1f: the
/// source's own keyword grant.
pub(super) fn capabilities(
    what: &SetExpr,
    changes: &[Change],
    until: &Until,
    out: &mut BTreeSet<Capability>,
) {
    for change in changes {
        match change {
            Change::Protection { .. } if !change.grants_keywords() => {
                out.insert(Capability::QualityProtectionV1);
            }
            change if change.grants_keywords() => {
                grant_capabilities(&change.possible_keywords(), out)
            }
            // CR 113.10a: the surfaces a static's grants name.
            Change::GrantAbility {
                ability: GrantedAbility::Activated(_),
            } => {
                out.insert(Capability::GrantedActivatedAbilitiesV1);
            }
            Change::GrantAbility {
                ability: GrantedAbility::Mana(_),
            } => {
                out.insert(Capability::GrantedManaAbilitiesV1);
            }
            Change::GrantAbility {
                ability: GrantedAbility::Static(held),
            } => {
                let holder = crate::CardKind::Creature;
                out.insert(held.effect.capability(holder, held.functioning_zone));
            }
            _ => {}
        }
    }
    // CR 611.2a-b: what outlives its turn, or reads a value as it begins,
    // names the lasting resolved-characteristics surface.
    let turn = *until == Until::EndOfTurn;
    let grants = changes.iter().all(Change::grants);
    out.extend(changes.iter().filter_map(|change| match change {
        Change::Controller { .. } => Some(Capability::ResolvedControlV1),
        Change::PowerToughness { .. } if turn && change.fixed_amounts() => match what {
            SetExpr::One {
                object: Ref::Target { .. } | Ref::EventObject { .. } | Ref::AttachedTo,
            }
            | SetExpr::Targets { .. } => Some(Capability::TemporaryPowerToughnessV1),
            SetExpr::Matching { .. } => Some(Capability::BoardWipesV1),
            _ => None,
        },
        _ if grants && turn => {
            (*what == SetExpr::source()).then_some(Capability::ActivatedSourceKeywordGrantV1)
        }
        _ => Some(Capability::ResolvedCharacteristicsV1),
    }));
}
