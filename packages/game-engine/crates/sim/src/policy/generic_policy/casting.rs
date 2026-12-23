//! Casting, X-choice, mana planning, face-up/face-down, and land-entry heuristics.

use super::{announced_x, has_required_cost, in_viewers_hand, reactive_spell, spell_sacrifice};
use crate::policy::{
    Action, Candidate, CardKind, Color, FaceUpRoute, ManaCost, ObjectHandle, Observation,
    PaymentAction, PlayerId, Quantity, Strategy, Viewer, Zone, mana_policy,
};
use mtg_contracts::{
    CardFace, CastOption, CastRole, CastZone, Definition, FaceLayout, SpellProgram, SpellTiming,
    StaticEffect, TargetDomain, kernel, kir,
};
use mtg_core::{Declaration, OptionRef, PermittedView, Proposal, VisibleObject};

/// CR 601.2f: what this cast costs for its own price, with nothing announced.
fn own_price(game: &mtg_core::Game, viewer: PlayerId, action: &Action<Viewer>) -> Option<ManaCost> {
    let ways = game.proposals(viewer, action).ok()?;
    let way = ways.iter().find(|way| way.needs.is_none())?;
    game.quote(way, &Declaration::default()).ok()
}

impl Strategy<'_> {
    /// `base` is the option that replaces the mana cost. `quote` is the
    /// engine's way to cast it (game, proposal, X); with it, each hybrid
    /// announcement is quoted in the lock order (CR 601.2f).
    fn casting_mana_plan(
        &self,
        view: &PermittedView,
        definition: &Definition,
        card: Option<&ObjectHandle>,
        base: Option<&CastOption>,
        cost: ManaCost,
        quote: Option<(&mtg_core::Game, &Proposal, &Declaration)>,
    ) -> Option<(
        Vec<mtg_contracts::HybridPayment>,
        std::collections::VecDeque<mana_policy::PlannedMana>,
    )> {
        let symbols = base.map_or(&definition.characteristics.hybrid_mana, |o| &o.hybrid);
        let quote = quote.filter(|_| !symbols.is_empty());
        let tap_kind = if definition.convoke {
            Some(CardKind::Creature)
        } else if definition.improvise {
            Some(CardKind::Artifact)
        } else {
            None
        };
        // CR 601.2f-h: each announcement's total is quoted in lock order
        // (announcements before reductions), then delve, convoke or
        // improvise may pay part of that total.
        mana_policy::first_funded_announcement(view, symbols, |choices, allow_sacrifice| {
            let total = match quote {
                Some((game, way, declared)) => {
                    let mut declared = declared.clone();
                    declared.hybrid = choices.to_vec();
                    game.quote(way, &declared).ok()?
                }
                None => {
                    let mut total = cost.clone();
                    for choice in choices {
                        choice.add_to(&mut total);
                    }
                    total
                }
            };
            let total = if definition.delve {
                crate::policy::delve_mana_due(total, view, card)
            } else {
                total
            };
            let modified = tap_kind.map(|kind| crate::policy::tap_payment_plan(view, &total, kind));
            let mut quotes = Vec::with_capacity(2);
            if let Some((due, reserved)) = &modified {
                quotes.push(mana_policy::FundingQuote {
                    reserved_energy: None,
                    cost: due,
                    reserved,
                });
            }
            quotes.push(mana_policy::FundingQuote {
                reserved_energy: None,
                cost: &total,
                reserved: &[],
            });
            mana_policy::plan_quotes(self.catalog, view, None, &[], &quotes, allow_sacrifice)
        })
    }

    /// A public upper estimate of the mana the viewer can make, from
    /// production symbols and floating mana; no deck-size bound or
    /// catalog fingerprint is involved.
    pub(in super::super) fn mana_upper(&self, v: &PermittedView) -> usize {
        v.objects
            .iter()
            .filter(|o| crate::policy::in_play(o) && o.controller == v.viewer && !o.tapped)
            .map(|o| {
                self.def(o.values_oracle_id())
                    .ok()
                    .map(|d| {
                        d.mana_abilities
                            .iter()
                            .chain(mana_policy::granted_mana(self.catalog, o).map(|(_, a)| a))
                            .map(|a| {
                                match mana_policy::active_production(
                                    v,
                                    o.controller,
                                    Some(o),
                                    &a.production,
                                )
                                .as_ref()
                                {
                                    mtg_contracts::ManaProduction::Fixed { symbols } => {
                                        symbols.len()
                                    }
                                    mtg_contracts::ManaProduction::ChooseDevotion {} => {
                                        [Color::W, Color::U, Color::B, Color::R, Color::G]
                                            .into_iter()
                                            .filter_map(|color| {
                                                mana_policy::devotion(v, v.viewer, color).to_u32()
                                            })
                                            .max()
                                            .unwrap_or_default()
                                            as usize
                                    }
                                    mtg_contracts::ManaProduction::Combination {
                                        count, ..
                                    } => mana_policy::repeated_amount(count, Some(o), |_, _| {
                                        v.objects.len()
                                    })
                                    .to_u32()
                                    .unwrap_or_default()
                                        as usize,
                                    mtg_contracts::ManaProduction::Repeated { symbols, count } => {
                                        let quantity =
                                            mana_policy::repeated_amount(count, Some(o), |_, _| {
                                                v.objects.len()
                                            });
                                        symbols.len().saturating_mul(
                                            quantity.to_u32().unwrap_or_default() as usize,
                                        )
                                    }
                                    mtg_contracts::ManaProduction::Bundles { options } => {
                                        options.iter().map(Vec::len).max().unwrap_or_default()
                                    }
                                    mtg_contracts::ManaProduction::Choose { amount, .. } => amount
                                        .as_fixed()
                                        .and_then(|n| n.to_u32())
                                        .map_or(0, |n| n as usize),
                                    _ => 1,
                                }
                            })
                            .max()
                            .unwrap_or(usize::from(
                                d.characteristics.kind == CardKind::Land && d.characteristics.basic,
                            ))
                    })
                    .unwrap_or(0)
            })
            .sum::<usize>()
            + v.players
                .iter()
                .find(|r| r.player == v.viewer)
                .map(|r| {
                    r.mana
                        .values()
                        .map(|n| n.to_string().parse::<usize>().unwrap_or(0))
                        .sum::<usize>()
                })
                .unwrap_or(0)
    }

    pub(in super::super) fn choose_x(
        &self,
        v: &PermittedView,
        d: &Definition,
        p: &SpellProgram,
        card: Option<&ObjectHandle>,
        base: Option<&CastOption>,
        quote: Option<(&mtg_core::Game, &Proposal)>,
    ) -> Option<Quantity> {
        let mana_upper = self.mana_upper(v);
        // CR 107.3a, 119.4, 704.5a: an X paid in life is bounded by life,
        // and never spends all of it. An X of sacrifices is bounded by the
        // permanents (CR 601.2b).
        let upper = if d.announces_x() || !d.required_terms_announce_x() {
            mana_upper
        } else if let Some(cost) = spell_sacrifice(d, p).filter(|cost| cost.announces_x()) {
            self.sacrifice_objects(v, &cost.filter).len()
        } else {
            v.players
                .iter()
                .find(|r| r.player == v.viewer)
                .and_then(|r| r.life.to_usize())
                .map_or(0, |life| life.saturating_sub(1))
        };
        // CR 601.2b-c: an exact- or up-to-X group names at most the
        // targets this policy would choose, opponents among them for "any
        // target" (CR 115.4), and a "mana value X or less"
        // card needs X of at least its printed mana value (exactly it for
        // "mana value X").
        let counted = matches!(p.variable_target_count(), Some(kir::VariableTargetCount::X));
        let wanted = p.targets.first().filter(|_| counted).map(|t| {
            let opponents = if t.domain == TargetDomain::AnyDamageTarget {
                v.players.iter().filter(|r| r.player != v.viewer).count()
            } else {
                0
            };
            opponents + self.desirable_objects(v, d, p, t, None).count()
        });
        let x_filtered = p
            .targets
            .first()
            .and_then(|t| Some((t, t.announced_x_mana_value()?)));
        let filtered_cards: Vec<(Quantity, Quantity)> = x_filtered
            .map(|(t, _)| {
                self.desirable_objects(v, d, p, t, None)
                    .filter_map(|o| {
                        let card = o.characteristics.as_ref()?;
                        Some((card.printed_mana_value(), self.value(o)))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let mut best = Quantity::zero();
        let mut chosen = None;
        // This is a bounded policy search, including on views with extended mana production.
        for n in usize::from(x_filtered.is_none())..=upper.min(64) {
            if wanted.is_some_and(|wanted| n > wanted) {
                break;
            }
            let x = Quantity::from(n as i64);
            let cost = match quote {
                Some((game, way)) => game
                    .quote(way, &Declaration::announcing([], Some(&x), &[]))
                    .ok()?,
                None => {
                    let mut cost = d.characteristics.mana_cost.clone();
                    cost.generic.add(&mtg_contracts::x_part(
                        d.characteristics.mana_cost_x,
                        Some(&x),
                    ));
                    cost
                }
            };
            let declared = Declaration::announcing([], Some(&x), &[]);
            let quote = quote.map(|(game, way)| (game, way, &declared));
            if self
                .casting_mana_plan(v, d, card, base, cost, quote)
                .is_none()
            {
                break;
            }
            // The best card the announced X admits; the smallest such X wins.
            let filtered_score = x_filtered.map(|(_, cmp)| {
                filtered_cards
                    .iter()
                    .filter(|(value, _)| match cmp {
                        kir::Cmp::Exactly => *value == x,
                        _ => *value <= x,
                    })
                    .map(|(_, score)| score.clone().max(Quantity::from(1)))
                    .max()
                    .unwrap_or_default()
            });
            let score = filtered_score
                .or_else(|| self.wipe_score(v, p, &x))
                .unwrap_or_else(|| {
                    let caps_draw = p.instructions.iter().any(|instruction| {
                        matches!(
                            instruction.verb(),
                            kernel!(Draw {
                                player: kir::PlayerExpr::Is { .. },
                                amount: announced_x!()
                            })
                        )
                    });
                    if caps_draw
                        && v.players
                            .iter()
                            .find(|player| player.player == v.viewer)
                            .is_none_or(|player| n >= player.library_count as usize)
                    {
                        Quantity::zero()
                    } else if counted || p.instructions.iter().any(announced_x) {
                        x.clone()
                    } else {
                        Quantity::zero()
                    }
                });
            if score > best {
                best = score;
                chosen = Some(x);
            }
        }
        chosen
    }

    pub(super) fn cast(
        &mut self,
        v: &PermittedView,
        o: &VisibleObject,
        d: &Definition,
        game: Option<&mtg_core::Game>,
    ) -> Option<Action<Viewer>> {
        // Split candidates use the engine's per-half decisions below.
        if d.layout == FaceLayout::Split {
            return None;
        }
        self.cast_face(v, o, d, CardFace::Front, game)
    }

    pub(super) fn cast_face(
        &mut self,
        v: &PermittedView,
        o: &VisibleObject,
        d: &Definition,
        face: CardFace,
        game: Option<&mtg_core::Game>,
    ) -> Option<Action<Viewer>> {
        if self.memory.payment.failed[usize::from(v.viewer.0)]
            .iter()
            .any(|failed| {
                matches!(failed, PaymentAction::Cast(id, zone, failed_face)
                if id == &d.oracle_id && *zone == o.zone && *failed_face == face)
            })
        {
            return None;
        }
        if !self.definition_ready(v, d)
            && (game.is_none()
                || (d.keyed_cast_options()).all(|(_, option)| option.program().is_none()))
        {
            return None;
        }
        // Keep reactive modes available for their priority window rather than
        // spending the card on its unconditional mode during development.
        if let Some(p) = &d.spell
            && p.timing == SpellTiming::Instant
            && reactive_spell(d, p)
            && !self.reactive_ready(v, d, p)
        {
            return None;
        }
        let graveyard = o.zone == (Zone::Graveyard { owner: v.viewer });
        // CR 709.3a: d is the chosen face. An observation alone can
        // price its printed graveyard route only.
        if game.is_none() && graveyard && !d.can_cast_from_graveyard() {
            return None;
        }
        // CR 118.9: the graveyard route may replace the mana cost. The quote
        // checks what it takes besides.
        let route = (d.opening(CastZone::Graveyard))
            .filter(|_| graveyard)
            .map(|(_, option)| option);
        let base = route.filter(|option| option.role == CastRole::Instead);
        let route_mana = base.map(CastOption::mana_paid);
        // CR 601.2a-b: the ways the engine lets it be cast now.
        let ways = game.map(|game| {
            let action = Action::cast(o.handle.clone(), face);
            game.proposals(v.viewer, &action).unwrap_or_default()
        });
        let own = (ways.iter().flatten()).find(|way| way.needs.is_none());
        let quote = game.zip(own);
        // CR 601.2c, 601.2f: when a reduction counts the targets still to be
        // announced, this quote is only the highest the total can lock at;
        // it never withholds the cast. Target choice prices the real total.
        // Read only when no plan is found.
        let bounded = || {
            game.is_some_and(|game| {
                game.cast_cost_reduced_by_targets(v.viewer, &o.handle, face)
                    .unwrap_or(false)
            })
        };
        let x = if let Some(p) = &d.spell
            && (base.map_or(d.announces_x(), |option| option.x > 0) || d.required_mana_x())
        {
            let castable = game.is_none() || own.is_some();
            match castable
                .then(|| self.choose_x(v, d, p, Some(&o.handle), base, quote))
                .flatten()
            {
                Some(x) => Some(x),
                // CR 107.3: zero is the least X; the lock prices the rest.
                None if bounded() => Some(Quantity::zero()),
                None => return None,
            }
        } else {
            None
        };
        // CR 118.8: the cost it pays of a required choice, mana before
        // anything it would give up.
        let mut branch = None;
        if d.cast_options.iter().any(CastOption::branch) {
            let (game, way) = quote?;
            let mut payable = game.payable_branches(way).ok()?;
            payable.sort_by_key(|key| d.cast_option(*key).is_none_or(|o| o.mana.is_none()));
            let branched = payable.into_iter().find(|key| {
                let declared = Declaration::announcing([OptionRef::Printed(*key)], x.as_ref(), &[]);
                game.quote(way, &declared).is_ok_and(|cost| {
                    let quote = Some((game, way, &declared));
                    self.casting_mana_plan(v, d, Some(&o.handle), base, cost, quote)
                        .is_some()
                })
            })?;
            branch = Some(OptionRef::Printed(branched));
        }
        let declared = Declaration::announcing(branch.clone(), x.as_ref(), &[]);
        let ordinary_cost = match game {
            Some(game) => own.and_then(|way| game.quote(way, &declared).ok()),
            // CR 601.2f: use an engine quote for a graveyard cast with
            // nonmana payments, which the engine checks along with the mana.
            None if route.is_some_and(|option| !option.terms.is_empty()) => return None,
            None if d.static_abilities.iter().any(|a| {
                matches!(
                    &a.effect,
                    StaticEffect::Rule {
                        rule: kir::StaticRule::SpellCost {
                            multiplier: Some(kir::Amount::CountPlayers { .. }),
                            ..
                        },
                        ..
                    }
                )
            }) =>
            {
                return None;
            }
            None => {
                let mut cost = route_mana.unwrap_or_else(|| d.characteristics.mana_cost.clone());
                let printed = base.map_or(d.characteristics.mana_cost_x, |option| option.x);
                cost.generic
                    .add(&mtg_contracts::x_part(printed, x.as_ref()));
                if o.zone == (Zone::Command { owner: v.viewer })
                    && let Some(c) = v
                        .commanders
                        .iter()
                        .find(|c| c.oracle_id == o.oracle_id && c.history.owner == v.viewer)
                {
                    cost.generic.add(&c.next_tax);
                }
                Some(cost)
            }
        };
        let symbols = base.map_or(&d.characteristics.hybrid_mana, |option| &option.hybrid);
        let unchanged_cost = symbols.is_empty() && !has_required_cost(d);
        let mut selected_cost = own.zip(branch).and_then(|(way, key)| way.option_id(&key));
        let (mut cost, choices, mut plan) = match ordinary_cost.clone().and_then(|cost| {
            let (choices, plan) = self.casting_mana_plan(
                v,
                d,
                Some(&o.handle),
                base,
                cost.clone(),
                quote.map(|(game, way)| (game, way, &declared)),
            )?;
            Some((cost, choices, plan))
        }) {
            Some(plan) => plan,
            // The payment step plans from the total that locks.
            None if bounded()
                && let Some(cost) = ordinary_cost =>
            {
                (cost, vec![], std::collections::VecDeque::new())
            }
            // CR 118.9: try the printed alternative if the ordinary cast
            // has no legal, funded plan.
            None => {
                if x.is_some() {
                    return None;
                }
                // Only the engine quote includes the tax, increases and
                // reductions that lock with the alternative (CR 601.2f); an
                // observation alone never plans one.
                let (way, option) = (ways.iter().flatten()).find_map(|way| {
                    let option = match way.needs.as_ref()? {
                        OptionRef::Printed(key) => d.cast_option(*key)?,
                        _ => return None,
                    };
                    (option.x == 0).then_some((way, option))
                })?;
                let alt = game?.quote(way, &Declaration::default()).ok()?;
                let (choices, plan) =
                    self.casting_mana_plan(v, d, Some(&o.handle), Some(option), alt.clone(), None)?;
                selected_cost = way.option_id(way.needs.as_ref()?);
                (alt, choices, plan)
            }
        };
        // CR 702.33c: Develop buys one repeatable payment when the locked
        // total can be funded. A quote prices it before any reductions, and
        // prices no chosen object, so a payment that takes one is never free.
        if selected_cost.is_none()
            && unchanged_cost
            && let Some((game, way)) = quote
            && let Some((key, _)) = d
                .keyed_cast_options()
                .find(|(_, option)| option.repeats() && option.chosen_object().is_none())
                .map(|(key, option)| (OptionRef::Printed(key), option))
            && let Ok(with_additional) = game.quote(
                way,
                &Declaration::announcing([key.clone()], x.as_ref(), &[]),
            )
            && let Some((_, funded)) =
                self.casting_mana_plan(v, d, Some(&o.handle), base, with_additional.clone(), None)
        {
            cost = with_additional;
            plan = funded;
            selected_cost = way.option_id(&key);
        }
        self.memory.payment.announced_cost = unchanged_cost.then_some(cost);
        self.memory.hybrid_choices = choices;
        self.memory.selected_cast_cost = selected_cost;
        self.memory.planned_x = x;
        self.memory.mana_plan = plan;
        self.memory.payment.action = Some(PaymentAction::Cast(d.oracle_id.clone(), o.zone, face));
        Some(Action::cast(o.handle.clone(), face))
    }

    pub(super) fn granted_cast(
        &mut self,
        observation: &Observation,
        object: &VisibleObject,
        game: &mtg_core::Game,
    ) -> Option<Action<Viewer>> {
        let view = &observation.view;
        let root = self.def(object.values_oracle_id()).ok()?;
        for candidate in &observation.decision.as_ref()?.candidates {
            let Candidate::Action {
                action: action @ Action::CastGranted { card, face, .. },
            } = candidate
            else {
                continue;
            };
            if *card != object.handle {
                continue;
            }
            let face = CardFace::from(*face);
            let definition = root.face(face)?;
            let attempt = PaymentAction::Cast(definition.oracle_id.clone(), object.zone, face);
            if definition.announces_x()
                || definition.required_mana_x()
                || !definition.characteristics.hybrid_mana.is_empty()
                || !self.definition_ready(view, definition)
                || self.memory.payment.failed[usize::from(view.viewer.0)].contains(&attempt)
            {
                continue;
            }
            let Some(cost) = own_price(game, view.viewer, action) else {
                continue;
            };
            let Some((choices, plan)) = self
                .casting_mana_plan(view, definition, Some(card), None, cost.clone(), None)
                .or_else(|| {
                    // CR 601.2c, 601.2f: a bound, not the locked total.
                    game.cast_cost_reduced_by_targets(view.viewer, card, face)
                        .unwrap_or(false)
                        .then(|| (vec![], std::collections::VecDeque::new()))
                })
            else {
                continue;
            };
            self.memory.payment.announced_cost = Some(cost);
            self.memory.hybrid_choices = choices;
            self.memory.mana_plan = plan;
            self.memory.payment.action = Some(attempt);
            return Some(action.clone());
        }
        None
    }

    /// Whether the pending priority decision offers this exact action.
    pub(super) fn offered(observation: &Observation, action: &Action<Viewer>) -> bool {
        observation.decision.as_ref().is_some_and(|d| {
            d.candidates
                .iter()
                .any(|c| matches!(c, Candidate::Action { action: offered } if offered == action))
        })
    }

    /// CR 702.37e, 701.40b: turn a face-down permanent this player controls
    /// face up when the visible mana can pay a permission's cost. The
    /// controller sees the card it controls (CR 708.5).
    pub(super) fn turn_face_up(&mut self, observation: &Observation) -> Option<Action<Viewer>> {
        let v = &observation.view;
        let face_down = v
            .objects
            .iter()
            .filter(|o| o.zone == Zone::Battlefield && o.controller == v.viewer && o.face_down);
        for (o, route) in face_down
            .flat_map(|o| [FaceUpRoute::Morph, FaceUpRoute::ManaCost].map(|route| (o, route)))
        {
            let action = Action::TurnFaceUp {
                object: o.handle.clone(),
                route,
            };
            let failed = PaymentAction::TurnFaceUp(o.handle.clone(), route);
            if !Self::offered(observation, &action)
                || self.memory.payment.failed[usize::from(v.viewer.0)].contains(&failed)
            {
                continue;
            }
            let Ok(d) = self.def(o.values_oracle_id()) else {
                continue;
            };
            let (cost, symbols) = match (route, d.face_down.as_ref()) {
                (FaceUpRoute::Morph, Some(f)) => (f.cost.clone(), &[][..]),
                (FaceUpRoute::Morph, None) => continue,
                (FaceUpRoute::ManaCost, _) => (
                    d.characteristics.mana_cost.clone(),
                    &d.characteristics.hybrid_mana[..],
                ),
            };
            // CR 107.4e–f, 119.4: a hybrid or Phyrexian cost is planned with
            // its announcement, which the hybrid question then answers.
            let (choices, plan) = if symbols.is_empty() {
                let Some(plan) = mana_policy::plan_for(self.catalog, v, &cost, None) else {
                    continue;
                };
                (vec![], plan)
            } else {
                let Some(planned) =
                    mana_policy::hybrid_plan(self.catalog, v, cost.clone(), symbols)
                else {
                    continue;
                };
                planned
            };
            let mut due = cost;
            for choice in &choices {
                choice.add_to(&mut due);
            }
            self.memory.hybrid_choices = choices;
            self.memory.payment.announced_cost = Some(due);
            self.memory.mana_plan = plan;
            self.memory.payment.action = Some(failed);
            return Some(action);
        }
        None
    }

    /// CR 702.37a: cast a morph card from hand face down when its printed
    /// cast was not chosen. Only the rules quote prices it (CR 601.2f: {3}
    /// plus tax and increases such as Sphere of Resistance, less
    /// reductions), so an observation alone plans no face-down cast.
    pub(super) fn cast_face_down(
        &mut self,
        observation: &Observation,
        game: Option<&mtg_core::Game>,
    ) -> Option<Action<Viewer>> {
        let v = &observation.view;
        for o in v.objects.iter().filter(|o| in_viewers_hand(v, o)) {
            let action = Action::CastFaceDown {
                card: o.handle.clone(),
            };
            let failed = PaymentAction::CastFaceDown(o.handle.clone());
            if !Self::offered(observation, &action)
                || self.memory.payment.failed[usize::from(v.viewer.0)].contains(&failed)
            {
                continue;
            }
            let Some(cost) = game.and_then(|game| own_price(game, v.viewer, &action)) else {
                continue;
            };
            let Some(plan) = mana_policy::plan_for(self.catalog, v, &cost, None) else {
                continue;
            };
            self.memory.payment.announced_cost = Some(cost);
            self.memory.mana_plan = plan;
            self.memory.payment.action = Some(failed);
            return Some(action);
        }
        None
    }

    pub(super) fn reactive_spells_with_game(
        &mut self,
        v: &PermittedView,
        game: Option<&mtg_core::Game>,
    ) -> Result<Option<Action<Viewer>>, String> {
        for o in v.objects.iter().filter(|o| in_viewers_hand(v, o)) {
            let d = self.def(o.values_oracle_id())?;
            let Some(p) = &d.spell else { continue };
            if p.timing == SpellTiming::Instant
                && self.reactive_ready(v, d, p)
                && let Some(r) = self.cast(v, o, d, game)
            {
                return Ok(Some(r));
            }
        }
        Ok(None)
    }

    /// Whether a land played from the viewer's hand now would enter tapped
    /// under this policy (CR 614.12): printed tapped entry; an entry life
    /// payment, which this policy always declines (no stack, so
    /// `optional_effect` is false), so a shockland counts as tapped; or an
    /// entry reveal with no other matching hand card. Conditional entry
    /// counts as untapped for this estimate.
    pub(super) fn land_enters_tapped(&self, v: &PermittedView, land: &VisibleObject) -> bool {
        use mtg_core::query::{in_view, matches_pred};
        let Ok(d) = self.def(land.values_oracle_id()) else {
            return true;
        };
        d.static_abilities.iter().any(|a| match &a.effect {
            kir::StaticEffect::EntersTapped {
                affects: kir::Scope::Source,
                condition: None,
            }
            | kir::StaticEffect::PayLifeOrEnterTapped { .. } => true,
            kir::StaticEffect::RevealOrEnterTapped { filter } => !v.objects.iter().any(|o| {
                o.handle != land.handle
                    && in_viewers_hand(v, o)
                    && matches_pred(&in_view(v, o), v.viewer, filter).is_yes()
            }),
            _ => false,
        })
    }
}
