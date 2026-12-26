//! Installed replacement and damage-prevention effects.
use crate::kir::check::{EvaluatedVerb, KirError, Tiers, Walk, check, names_object, unaudited};
use crate::kir::lasting::Lasts;
use crate::kir::{
    Acting, Context, DamageEvent, DestinationOfHit, Env, EventChange, MoveCause, PaidObjects, Past,
    PlayerExpr, Pred, PreventionAmount, Ref, RefKind, ReplacedEvent, Replacement, ReplacementUses,
    Scope, StepRole, TokenChange, Until, ZoneExpr,
};
use crate::{FunctioningZone, TargetRoute};

impl Walk<'_, '_> {
    /// What a replacement record or a ban names as its instruction resolves.
    pub(super) fn replaced_names(&mut self, named: &[Ref]) -> Result<(), KirError> {
        for object in named {
            // CR 607.2d, 608.2h: a value is saved as the effect is created.
            if matches!(self.reference(object)?, RefKind::Value(_)) {
                continue;
            }
            self.expect(
                object,
                &[
                    RefKind::Object,
                    RefKind::Player,
                    RefKind::Entity,
                    RefKind::Pool,
                ],
                "replaced event operand",
            )?;
        }
        Ok(())
    }

    /// CR 611.2a, 614.1, 615.1: the replacement effects an instruction may
    /// create.
    pub(super) fn audit_installed_replacement(
        &self,
        replacement: &Replacement,
        until: &Until,
    ) -> Result<Tiers, KirError> {
        if replacement.optional {
            return unaudited("optional installed replacement");
        }
        match (&replacement.event, &replacement.change, &replacement.uses) {
            (ReplacedEvent::Damage(event), ..) => {
                return self.audit_installed_damage(replacement, event, until);
            }
            (ReplacedEvent::Move { .. }, ..) => self.audit_resolved_move(replacement, until),
            (
                ReplacedEvent::Destroy {
                    object,
                    regeneration: true,
                },
                EventChange::Nothing,
                ReplacementUses::Next,
            ) if replacement.regenerates_only() => {
                if *until != Until::EndOfTurn {
                    return unaudited("destruction replacement duration");
                }
                match object.named() {
                    Some((what, [])) if *object == Scope::one(*what) => self.audit_regenerate(what),
                    // CR 608.2h, 611.2c: every permanent the filter matches
                    // as the instruction is performed.
                    None => match object {
                        Scope::Matching {
                            filter,
                            member: None,
                            zone: ZoneExpr::Battlefield,
                        } => self.reads(&ZoneExpr::Battlefield, filter),
                        _ => unaudited("regeneration recipient"),
                    },
                    _ => unaudited("regeneration recipient"),
                }
            }
            _ => return self.audit_installed_count(replacement, until),
        }
        .map(|()| Tiers::ALL)
    }

    /// CR 614.1a, 614.6: "if you would gain life this turn, [that much]
    /// changes instead", or the instructions that happen instead of the next
    /// such event (CR 614.11).
    fn audit_installed_count(
        &self,
        replacement: &Replacement,
        until: &Until,
    ) -> Result<Tiers, KirError> {
        if replacement.link.is_some() {
            return unaudited("installed replacement has no linked ability");
        }
        let Replacement {
            event,
            change,
            then,
            uses,
            ..
        } = replacement;
        let watched = match event {
            // One mana ability can settle before anyone could be asked.
            ReplacedEvent::ProduceMana => false,
            // CR 111.2: the effect's controller creates the tokens it counts.
            ReplacedEvent::CreateTokens { .. } => matches!(
                change,
                EventChange::Tokens {
                    change: TokenChange::Multiply { .. }
                }
            ),
            ReplacedEvent::PutCounters { on, .. } => match &on.permanents {
                None => on.players.is_some(),
                Some(scope) => self.installed_scope(scope, false, |rest| {
                    crate::kir::Acting::Permanent.reads(rest)
                })?,
            },
            _ => true,
        };
        let used = match uses {
            ReplacementUses::Each => true,
            ReplacementUses::Next => matches!(event, ReplacedEvent::DrawCard { .. }),
            ReplacementUses::Amount { .. } => false,
        };
        if !watched
            || !used
            || !until.admits(&Lasts::Replacement(replacement))
            || then.is_some() && *change != EventChange::Nothing
            || !crate::kir::statics::counted_change(event, change).map_err(KirError::Unaudited)?
        {
            return unaudited("installed replacement");
        }
        for player in event.players() {
            if !self.replaced_player(player)? {
                return unaudited("installed replacement player");
            }
        }
        self.audit_body(replacement)
    }

    /// CR 608.2h, 611.2c: whose events an installed effect watches: "you",
    /// your opponents, everyone's, or those of a player it names as it is
    /// created.
    fn replaced_player(&self, player: &PlayerExpr) -> Result<bool, KirError> {
        Ok(match player {
            PlayerExpr::EachPlayer => true,
            PlayerExpr::Is {
                who: Ref::Target { slot, .. },
            } => self.target(*slot)?.is_player(),
            PlayerExpr::Is {
                who: Ref::EventPlayer { .. },
            } => true,
            player => {
                let context = self.env.context;
                *player == PlayerExpr::you(context) || *player == PlayerExpr::opponents(context)
            }
        })
    }

    /// CR 614.6, 615.5, 615.12: the instructions that happen instead, or
    /// after what is left of the event.
    fn audit_body(&self, replacement: &Replacement) -> Result<Tiers, KirError> {
        let Some(body) = &replacement.then else {
            return Ok(Tiers::ALL);
        };
        crate::kir::tiers::validate_body(replacement, self.env.source_zone)
            .map_err(KirError::Unaudited)?;
        let event = replacement.body_event();
        let env = Env {
            context: Context::Triggered,
            source_zone: self.env.source_zone,
            targets: &[],
            event: event.as_ref(),
            in_combat: false,
            cast_options: &[],
            given: None,
            links: crate::kir::Links::default(),
            aura: false,
            spell_grantor: false,
            granted: false,
            announced_x: false,
            divided: false,
            paid: PaidObjects::None,
            exiles_source: false,
            chosen_counter_removal: false,
        };
        Ok(check(body, &env)?.tiers)
    }

    /// CR 614.1a, 702.84a: objects that would move this turn are exiled
    /// instead; or one that is named, for as long as it stays there.
    pub(super) fn audit_resolved_move(
        &self,
        replacement: &Replacement,
        until: &Until,
    ) -> Result<(), KirError> {
        let Some((subject, from, to, cause)) = replacement.exiled_instead() else {
            return unaudited("resolving move replacement scope or destination");
        };
        let named = subject.named();
        if !until.admits(&Lasts::Replacement(replacement)) {
            return unaudited("resolving move replacement duration");
        }
        if self.scan {
            return Ok(());
        }
        let you = PlayerExpr::static_controller();
        if let Some(cause) = cause {
            return match (cause, from, to, subject.filter()) {
                (MoveCause::NotCast, None, Some(ZoneExpr::Battlefield), Some(filter))
                    if named.is_none() && crate::kir::statics::uncast_entrant(&filter) =>
                {
                    Ok(())
                }
                _ => unaudited("resolving move replacement cause"),
            };
        }
        match (from, to) {
            (Some(ZoneExpr::Battlefield), None | Some(ZoneExpr::Graveyards)) => {}
            // CR 400.6: "from anywhere" reads the card where it is.
            (None, Some(graveyard))
                if (*graveyard == ZoneExpr::Graveyards
                    || matches!(graveyard, ZoneExpr::Graveyard { of } if *of == you))
                    && named.is_none()
                    && subject
                        .filter()
                        .is_some_and(|filter| crate::kir::Acting::Mover.reads(&filter)) =>
            {
                return Ok(());
            }
            _ => return unaudited("resolving move replacement zones"),
        }
        match named {
            Some((
                Ref::Past {
                    of: Past::Step { id },
                    role: StepRole::Objects,
                    ..
                },
                rest,
            )) => self.audit_moved_result(*id, &Pred(rest.to_vec())),
            Some((what, [])) if self.damage_object(what, true)? => Ok(()),
            Some(_) => unaudited("resolving move replacement needs one permanent"),
            None => audit_plain_facts(&subject.filter().expect("a matching scope")),
        }
    }

    /// CR 608.2c: what an earlier step of this sequence dealt damage to
    /// ("dealt damage this way") or put onto the battlefield ("it").
    pub(super) fn audit_moved_result(&self, id: u32, rest: &Pred) -> Result<(), KirError> {
        match self.producer(id) {
            Some(producer)
                if producer.verb() == Some(EvaluatedVerb::Damage)
                    || producer.reaches() == Some(&ZoneExpr::Battlefield) =>
            {
                audit_plain_facts(rest)
            }
            _ => unaudited("a moved result needs damage or an entry"),
        }
    }

    /// CR 609.7, 614.9, 615.1, 615.7, 615.8: "prevent all [combat] damage
    /// that would be dealt this turn" by, to or involving some sources and
    /// recipients, the next such damage or the next N of it, or "all damage
    /// that would be dealt to those is dealt to this instead". Matching
    /// sources and recipients are read when the damage would be dealt;
    /// those it names keep the incarnation they had as it was created.
    fn audit_installed_damage(
        &self,
        replacement: &Replacement,
        event: &DamageEvent,
        until: &Until,
    ) -> Result<Tiers, KirError> {
        let shape = || KirError::Unaudited("installed damage replacement".into());
        if !until.admits(&Lasts::Replacement(replacement)) {
            return unaudited("installed damage replacement duration");
        }
        if let Until::AsLongAs { cond } = until {
            self.audit_as_long_as(cond, false)?;
        }
        if !event.admits_change(replacement) {
            return Err(shape());
        }
        let has_body = replacement.then.is_some();
        let single = event.to.as_ref().is_some_and(|on| {
            on.announced().is_some()
                || on.permanents.is_none() && matches!(on.players, Some(PlayerExpr::Is { .. }))
                || on.players.is_none()
                    && on.permanents.as_ref().is_some_and(|s| s.named().is_some())
        });
        let one_source = event.by.as_ref().is_some_and(|by| by.named().is_some());
        let shaped = match &replacement.change {
            EventChange::Prevent {
                amount: PreventionAmount::All,
            } => {
                // CR 615.8: "the next time a creature would" is one source's
                // damage; its recipient chooses whose among simultaneous ones.
                let next_of_any = replacement.uses == ReplacementUses::Next
                    && !one_source
                    && event.by.is_some()
                    && !has_body;
                (has_body || next_of_any || !event.each_source && !event.each_recipient)
                    && match &replacement.uses {
                        ReplacementUses::Each => true,
                        // CR 615.8: "the next time" that one source would.
                        ReplacementUses::Next => one_source || next_of_any,
                        ReplacementUses::Amount { .. } => true,
                    }
            }
            EventChange::Prevent {
                amount: PreventionAmount::Half { .. },
            } => single && one_source && !has_body && replacement.uses == ReplacementUses::Next,
            EventChange::Redirect { to } => {
                !has_body
                    && (!event.each_source || single)
                    && !event.each_recipient
                    && event.to.is_some()
                    && match &replacement.uses {
                        ReplacementUses::Each => true,
                        ReplacementUses::Next => one_source || single && event.by.is_some(),
                        ReplacementUses::Amount { .. } => false,
                    }
                    && match to {
                        DestinationOfHit::Bound(Ref::Controller { .. } | Ref::AttachedTo) => true,
                        DestinationOfHit::Bound(to) => self.damage_object(to, true)?,
                        _ => true,
                    }
            }
            EventChange::Amount { .. } => {
                !has_body
                    && !event.each_source
                    && !event.each_recipient
                    && replacement.uses == ReplacementUses::Each
            }
            _ => false,
        };
        if !shaped {
            return Err(shape());
        }
        if let Some(by) = &event.by
            && !match by {
                Scope::Matching {
                    filter,
                    zone: ZoneExpr::Stack,
                    member: None,
                } => Acting::Spell.reads(filter) && !names_object(filter),
                _ => self.installed_damage_scope(by, false)?,
            }
        {
            return Err(shape());
        }
        if let Some(who) = &event.involving
            && (event.by.is_some()
                || event.to.is_some()
                || !self.installed_damage_scope(who, false)?)
        {
            return Err(shape());
        }
        if let Some(to) = &event.to {
            // CR 115.4: one announced player or permanent is both halves.
            let announced = to.announced().filter(|_| to.players.is_some());
            let players = match &to.players {
                None => true,
                Some(player) => announced.is_some() || self.replaced_player(player)?,
            };
            let permanents = match &to.permanents {
                None => to.players.is_some(),
                Some(scope) => self.installed_damage_scope(scope, announced.is_some())?,
            };
            if !players || !permanents {
                return Err(shape());
            }
        }
        self.audit_body(replacement)
    }

    /// One object an installed damage effect names (CR 608.2h, 609.7a):
    /// this permanent or its host, an announced permanent, the permanent
    /// the event names or the source chosen as the effect was created.
    /// `entity` also takes "any target".
    fn damage_object(&self, what: &Ref, entity: bool) -> Result<bool, KirError> {
        Ok(match what {
            Ref::Source => {
                self.env.context != Context::Spell
                    && self.env.source_zone == FunctioningZone::Battlefield
            }
            Ref::AttachedTo | Ref::BoundVar { .. } => true,
            Ref::Target { slot, .. } => match self.target(*slot)?.route() {
                Some(TargetRoute::Object) => self.permanent_target(*slot)?,
                Some(TargetRoute::Entity) => entity,
                _ => false,
            },
            Ref::EventObject { role } => {
                self.audit_continuous_event_object(*role)?;
                true
            }
            _ => false,
        })
    }

    fn installed_damage_scope(&self, scope: &Scope, entity: bool) -> Result<bool, KirError> {
        self.installed_scope(scope, entity, |is| crate::kir::Acting::Permanent.reads(is))
    }

    /// CR 608.2h: the permanents an installed effect watches: one it names,
    /// those of a player it names, and what `readable` says about them.
    fn installed_scope(
        &self,
        scope: &Scope,
        entity: bool,
        readable: impl Fn(&Pred) -> bool,
    ) -> Result<bool, KirError> {
        let Scope::Matching {
            filter,
            member: None,
            zone: ZoneExpr::Battlefield,
        } = scope
        else {
            return Ok(false);
        };
        let rest = match scope.named() {
            Some((what, rest)) => {
                if !self.damage_object(what, entity)? {
                    return Ok(false);
                }
                Pred(rest.to_vec())
            }
            None => filter.clone(),
        };
        for who in scope.controllers() {
            if !self.replaced_player(&PlayerExpr::Is { who: *who })? {
                return Ok(false);
            }
        }
        let rest = rest.without_named_controllers().without_answers();
        Ok(readable(&rest) && !names_object(&rest))
    }
}

/// What a lasting effect reads of an object as its event would happen.
fn audit_plain_facts(facts: &Pred) -> Result<(), KirError> {
    if crate::kir::Acting::Permanent.reads(facts) && !names_object(facts) {
        Ok(())
    } else {
        unaudited("replaced object filter")
    }
}
