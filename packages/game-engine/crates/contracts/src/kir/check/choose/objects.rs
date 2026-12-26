//! Decided object choices (`ChoiceDomain::Objects`) and bound audits.
use crate::kir::check::{CardPool, KirError, RefKind, Walk, kind, names_object, unaudited};
use crate::kir::{Acting, Amount, Atom, CardPick, Node, Past, PlayerExpr, Ref, SetExpr, ZoneExpr};
use crate::{Capability, Compared, Quantity, Together};

impl Walk<'_, '_> {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn choose_objects(
        &mut self,
        node: &Node,
        var: u32,
        chooser: &PlayerExpr,
        from: &SetExpr,
        minimum: &Amount,
        maximum: &Amount,
        body: &Node,
    ) -> Result<(), KirError> {
        let attachment = node.attachment_operands();
        if let Some((what, to)) = attachment {
            self.attachment_choice(var, chooser, from, what, to)?;
        } else {
            self.control_player(chooser, true)?;
        }
        let cards = node.card_pick();
        if let Some(pick) = &cards {
            self.audit_card_pick(pick, from)?;
        } else {
            self.choose_objects_source(chooser, from)?;
        }
        self.nonnegative_question_amount(minimum)?;
        if (matches!(from, SetExpr::Union { .. }) || node.separated().is_some())
            && matches!(maximum, Amount::Count { set } if set == from)
        {
            self.amount(maximum)?;
        } else {
            self.nonnegative_question_amount(maximum)?;
        }
        let revealed = from.shown_cards().is_some();
        if !self.scan {
            if let Some(shown) = from.shown_cards()
                && !self.dread_actor(chooser)
            {
                // CR 701.20a,e: missing evidence is never a public audience.
                let public = self.shown_vars.contains(&shown.var);
                let visible =
                    self.inspected_zone(shown.var)
                        .is_some_and(|zone| match &zone.viewer {
                            Some(viewer) => viewer == chooser,
                            None => {
                                public
                                    && (chooser.is_you()
                                        || chooser.is_target()
                                        || node.separated().is_some())
                            }
                        });
                if !visible {
                    return unaudited("choice audience");
                }
            }
            if node.separated().is_none() {
                self.audit_choice(from, minimum, maximum)?;
            }
            if !revealed {
                self.out.capabilities.insert(if cards.is_some() {
                    Capability::ResolutionCardChoiceV1
                } else {
                    Capability::ResolutionObjectChoiceV1
                });
            }
        }
        self.picked_from(
            var,
            chooser,
            from,
            maximum,
            cards,
            attachment.is_some(),
            body,
        )
    }

    /// CR 700.3: `chooser` picks one of the two piles `set` was separated
    /// into, which `body` then reads as a pick from `set`.
    pub(super) fn choose_pile(
        &mut self,
        var: u32,
        chooser: &PlayerExpr,
        set: &SetExpr,
        first: u32,
        body: &Node,
    ) -> Result<(), KirError> {
        self.control_player(chooser, true)?;
        self.reference(&Ref::BoundVar { id: first })?;
        self.set(set)?;
        let any = Amount::Count { set: set.clone() };
        self.picked_from(var, chooser, set, &any, None, false, body)
    }

    #[allow(clippy::too_many_arguments)]
    /// `body`, performed once on what `chooser` picked from `from`.
    fn picked_from(
        &mut self,
        var: u32,
        chooser: &PlayerExpr,
        from: &SetExpr,
        maximum: &Amount,
        cards: Option<CardPick<'_>>,
        binding_attachment: bool,
        body: &Node,
    ) -> Result<(), KirError> {
        let pool = from.shown_cards().map(|shown| shown.var);
        self.bind(
            var,
            if pool.is_some() {
                RefKind::Inspected
            } else {
                RefKind::Pool
            },
        )?;
        let shown = pool.is_some_and(|pool| self.shown_vars.contains(&pool));
        self.pick(var, maximum.as_fixed() == Some(&Quantity::from(1)), shown);
        let permanents = matches!(
            from,
            SetExpr::Matching {
                zone: ZoneExpr::Battlefield,
                ..
            }
        );
        if permanents {
            // A choice of none copies nothing.
            let single = self.single_vars.contains(&var);
            self.permanent_choices.push((var, from.clone(), single));
        }
        let in_exile = matches!(
            from,
            SetExpr::Matching {
                zone: ZoneExpr::Exile,
                ..
            }
        );
        // `audit_control_set` admits targeted graveyard cards alone.
        let pooled = cards.is_some()
            || in_exile
            || matches!(from, SetExpr::Targets { .. })
            || self.earlier_cards(from);
        if pooled {
            self.card_pools.push(CardPool {
                var,
                hand: cards.as_ref().is_some_and(CardPick::hidden),
                command: (cards.as_ref())
                    .is_some_and(|pick| matches!(pick.zone, ZoneExpr::Command { .. })),
                exiled: in_exile || from.exiled_by_step() || from.reads_links(),
                taker: Some(chooser.clone()),
                owner: match from {
                    SetExpr::Matching {
                        zone:
                            ZoneExpr::Graveyard { of } | ZoneExpr::Hand { of } | ZoneExpr::Command { of },
                        ..
                    } => Some(of.clone()),
                    _ => None,
                },
                creature: matches!(from, SetExpr::Matching { filter, .. } if filter.only_creatures()),
            });
        }
        if binding_attachment {
            self.attachment_choices.push(var);
        }
        let zones = self.inspected_zones.len();
        if let Some(pool) = pool
            && let Some(zone) = self.inspected_zone(pool)
        {
            let zone = super::super::InspectedZone {
                var,
                ..zone.clone()
            };
            self.inspected_zones.push(zone);
        }
        let looked = pool.is_some_and(|pool| self.looked.contains(&pool));
        if looked {
            self.looked.push(var);
        }
        self.linked_pool = from.reads_links().then_some(var);
        // A single attachment choice only binds an operand of
        // this action. Its host can read the enclosing token step.
        let result = if binding_attachment {
            self.control_body(body, true)
        } else {
            // CR 608.2d: one choice performs its body once.
            self.nested_with(body, true, false)
        };
        self.linked_pool = None;
        self.inspected_zones.truncate(zones);
        if looked {
            self.looked.pop();
        }
        if binding_attachment {
            self.attachment_choices.pop();
        }
        if permanents {
            self.permanent_choices.pop();
        }
        if pooled {
            self.card_pools.pop();
        }
        self.bound.pop();
        result
    }

    /// CR 402.3, 608.2d: a player picks from a hand only when they can see
    /// it, so from their own; anyone picks from a public graveyard.
    fn audit_card_pick(&mut self, pick: &CardPick<'_>, from: &SetExpr) -> Result<(), KirError> {
        self.set(from)?;
        if self.scan {
            return Ok(());
        }
        if matches!(pick.zone, ZoneExpr::Graveyards) {
            return self.reads(pick.zone, pick.filter);
        }
        if !pick.of.names_one() {
            return unaudited("card choice from several players' zones");
        }
        self.names(pick.of)?;
        if let ZoneExpr::Command { of } = pick.zone {
            return Self::commanders_of(of, pick.filter);
        }
        if !pick.hidden() {
            return self.reads(pick.zone, pick.filter);
        }
        if pick.of != pick.player {
            return unaudited("card choice from a hand its chooser can't see");
        }
        self.reads_cards(pick.filter)
    }

    /// CR 903.3d: a set in the command zone is that player's commanders there.
    /// Nothing else in the zone is a card an effect moves.
    pub(in crate::kir::check) fn commanders_of(
        of: &PlayerExpr,
        filter: &crate::kir::Pred,
    ) -> Result<(), KirError> {
        match filter.0.as_slice() {
            [Atom::CommanderOf { player }] if *player == *of => Ok(()),
            _ => unaudited("command zone filter"),
        }
    }

    fn choose_objects_source(
        &mut self,
        chooser: &PlayerExpr,
        from: &SetExpr,
    ) -> Result<(), KirError> {
        // CR 608.2c: an earlier step's live result is read as the
        // choice is offered (core `live_result`).
        if let SetExpr::DamageSources { filter } = from {
            // CR 609.7a: "a source of your choice".
            self.pred(filter)?;
            if !self.scan
                && (!chooser.is_you()
                    || !Acting::Permanent.reads(&filter.without_answers())
                    || names_object(&filter.without_answers()))
            {
                return unaudited("damage source choice");
            }
        } else if let SetExpr::Past {
            of: Past::Step { .. } | Past::Linked { .. } | Past::Event { .. },
            ..
        } = from
        {
            self.set(from)?;
            if !self.scan && !self.earlier_permanents(from) && !self.earlier_cards(from) {
                return unaudited("live result choice");
            }
        } else if let SetExpr::Union { parts } = from {
            // CR 701.56a, 406.3: one selection across different
            // public zones. Only its own size supplies the bound.
            self.set(from)?;
            if !self.scan {
                for part in parts {
                    match part {
                        SetExpr::Matching {
                            zone: ZoneExpr::Battlefield,
                            ..
                        } => self.audit_control_set(part)?,
                        SetExpr::Matching {
                            zone: zone @ ZoneExpr::Exile,
                            filter,
                        } => self.reads(zone, filter)?,
                        _ => return unaudited("choice union needs public object sets"),
                    }
                }
            }
        } else if let SetExpr::Matching {
            zone: ZoneExpr::Battlefield,
            filter,
        } = from
            && !self.scan
            && (chooser.is_target() || self.supplies_event_player(chooser))
            && filter
                .0
                .iter()
                .any(|atom| matches!(atom, Atom::ControlledBy { player } if player == chooser))
        {
            // CR 608.2d: the named player chooses among permanents
            // they control, read in the same frame as the choice.
            self.set(from)?;
            self.reads(&ZoneExpr::Battlefield, filter)?;
        } else if let SetExpr::Matching {
            zone: zone @ ZoneExpr::Exile,
            filter,
        } = from
        {
            // CR 406.3: exile is public but for what a card there is.
            self.set(from)?;
            if !self.scan {
                self.reads(zone, filter)?;
            }
        } else {
            self.control_set(from)?;
        }
        Ok(())
    }

    /// CR 701.23a: what the cards a search finds must have in common. A
    /// stated quality lets the searcher find fewer, so a lone card fits.
    pub(super) fn picked_together(
        &mut self,
        from: &SetExpr,
        together: Option<&Together>,
        minimum: &Amount,
        maximum: &Amount,
    ) -> Result<(), KirError> {
        let Some(together) = together else {
            return Ok(());
        };
        let searched = (from.shown_cards())
            .filter(|shown| !shown.filter.is_empty() && shown.except.is_none())
            .and_then(|shown| self.inspected_zone(shown.var))
            .is_some_and(|zone| zone.searched);
        let fits = match together {
            Together::Same {
                by: Compared::LandType,
                with: None,
            }
            | Together::Different { by: Compared::Name } => true,
            Together::Each { of } => {
                for one in of {
                    self.pred(one)?;
                    self.reads_cards(one)?;
                }
                maximum.as_fixed() == Some(&Quantity::from(of.len() as i64))
                    && of.iter().all(|one| !one.is_empty())
            }
            _ => false,
        };
        let fixed = minimum.as_fixed().is_some() && maximum.as_fixed().is_some();
        // CR 608.2d: any number up to a limit, one after another, of what
        // everyone sees: a stop is always lawful.
        let public = match together {
            Together::Different { by } => {
                matches!(by, Compared::Name | Compared::Power | Compared::ManaValue)
            }
            Together::TotalAtMost { amount, .. } => {
                self.question_amount(amount)?;
                true
            }
            _ => false,
        } && matches!(from, SetExpr::Matching { zone, .. } if !zone.hidden())
            && minimum.as_fixed() == Some(&Quantity::zero());
        // CR 608.2d: a card for each slot, of any cards the player sees. As
        // many as can be are found one at a time: no card that still fits
        // keeps another slot from being filled.
        let slots = matches!(together, Together::Each { .. }) && fits && fixed;
        if !self.scan && !(searched && fits && fixed) && !slots && !public {
            return unaudited("what the picked objects have in common");
        }
        Ok(())
    }

    fn audit_choice(
        &self,
        from: &SetExpr,
        minimum: &Amount,
        maximum: &Amount,
    ) -> Result<(), KirError> {
        if let (Some(min), Some(max)) = (minimum.as_fixed(), maximum.as_fixed())
            && min > max
        {
            return kind("reversed choice bounds");
        }
        let one = Quantity::from(1);
        // CR 608.2h: how many to find is counted once, as they are picked.
        if (minimum == maximum || minimum.as_fixed() == Some(&Quantity::zero()))
            && (from.shown_cards())
                .and_then(|shown| self.inspected_zone(shown.var))
                .is_some_and(|zone| zone.searched)
        {
            return Ok(());
        }
        // CR 608.2d, 609.3, 800.4a: one pick of as many as a number read once,
        // or of up to so many. Core caps both bounds at the candidates left.
        let zoned = matches!(
            from.whole(),
            SetExpr::Matching {
                zone: ZoneExpr::Battlefield
                    | ZoneExpr::Hand { .. }
                    | ZoneExpr::Graveyard { .. }
                    | ZoneExpr::Graveyards
                    | ZoneExpr::Exile
                    | ZoneExpr::Command { .. },
                ..
            }
        );
        let earlier = matches!(
            from.whole(),
            SetExpr::Past {
                of: Past::Shown { .. }
                    | Past::Step { .. }
                    | Past::Linked { .. }
                    | Past::Event { .. },
                ..
            }
        );
        let shown = matches!(
            from.whole(),
            SetExpr::Past {
                of: Past::Shown { .. },
                ..
            }
        );
        if (zoned || shown || earlier && maximum.as_fixed().is_some())
            && (minimum == maximum || minimum.as_fixed().is_some_and(|least| *least <= one))
        {
            return Ok(());
        }
        if !matches!(
            from,
            SetExpr::Matching { .. }
                | SetExpr::Past {
                    of: Past::Step { .. } | Past::Linked { .. },
                    ..
                }
                | SetExpr::Union { .. }
                | SetExpr::DamageSources { .. }
                | SetExpr::Targets { .. }
        ) {
            return unaudited("choice needs a current public object set");
        }
        // CR 608.2d: choose one member, or as many as remain if none do.
        if matches!(from, SetExpr::DamageSources { .. })
            && minimum == maximum
            && minimum.as_fixed() == Some(&Quantity::from(1))
        {
            return Ok(());
        }
        // CR 608.2d, 701.56a, 800.4a: "any number" stays satisfiable as members leave.
        if matches!(
            from,
            SetExpr::Matching {
                zone: ZoneExpr::Battlefield,
                ..
            } | SetExpr::Union { .. }
                | SetExpr::Targets { .. }
        ) && minimum.as_fixed() == Some(&Quantity::zero())
            && matches!(maximum, Amount::Count { set } if set == from)
        {
            return Ok(());
        }
        // CR 800.4a/g: an interactive choice stores candidates and a chooser
        // across concessions. Core cannot replace a departed chooser or
        // refresh candidates. These bounds force the empty or entire set.
        if minimum == maximum
            && (minimum.as_fixed() == Some(&Quantity::zero())
                || matches!(minimum, Amount::Count { set } if set == from))
        {
            return Ok(());
        }
        unaudited("choice can suspend with stale candidates")
    }
}
