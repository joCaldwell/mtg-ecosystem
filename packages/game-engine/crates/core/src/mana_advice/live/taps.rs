//! What mana taps produce, tap triggers, multipliers, and spent-mana readers.
use super::steady::{
    Options, emblem_rows, functions_in, reads_power, relevant_zone, unsteady_sources,
};
use super::{Offer, objects_by_handle, offered_sources};
use crate::mana_advice::{
    AbilityRows, ObjectRows, PossibleAbilityLoss, Work, chosen_color, definition_faces,
    departure_stable, granted_ability, granted_mana, no_mana_text, object_rows,
    possible_ability_loss,
};
use crate::query::mana_made::MAX_LISTED_MANA;
use crate::query::mana_steps::step_effects;
use crate::query::production::{
    given_to_spells, mana_reads_pt, offer_reads_pt, on_cast, spent_mana_matters, tap_stable,
    triggers_on_mana_tap,
};
use crate::query::{self, GrantedRef, ObjectFacts, PlayerView, Tri};
use mtg_contracts::kir::{
    Atom, EventChange, EventPattern, Pred, ProducedType, Ref, ReplacedEvent, Replacement, Scope,
    StaticEffect, StaticRule, ZoneExpr,
};
use mtg_contracts::{
    CardKind, Catalog, Color, ManaAbility, ManaColors, ManaSplit, Quantity, QuantityModification,
    SpentRead, SpentReader, TriggerCondition, TriggeredAbility, spent_reads,
};
use mtg_view::{
    AskedMana, Decision, GrantedAbilityId, MadeMana, ManaEffect, ManaOption, ManaSource, ManaSteps,
    PayStep, PaymentAnchor, PermittedView, PlayerId, Shape, SpentWish, SureMana, Viewer,
    VisibleDuration, VisibleObject, Zone,
};
use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet};

/// Most mana counted of one trigger that asks for the color of each.
const MAX_ASKED: usize = 16;

pub(super) fn made_for(
    catalog: &Catalog,
    view: &PermittedView,
    decision: &Decision<Viewer>,
    steps: usize,
) -> MadeMana {
    let work = || Work {
        remaining: Some(steps),
    };
    MadeMana {
        reads: spent_wishes(catalog, view, decision, &mut work()).unwrap_or_default(),
        ..count_made(catalog, view, decision, &mut work()).unwrap_or_default()
    }
}

/// CR 601.2h, 603.2, 614.12: who reads the mana spent on the spell that the
/// viewer pays for: the spell's own text, and each permanent that triggers on
/// this cast or gives the entering permanent counters for it.
pub(super) fn spent_wishes(
    catalog: &Catalog,
    view: &PermittedView,
    decision: &Decision<Viewer>,
    work: &mut Work,
) -> Option<Vec<SpentWish>> {
    let Shape::Pay {
        anchor: Some(PaymentAnchor::Stack { .. }),
        cost,
        ..
    } = &decision.shape
    else {
        return None;
    };
    let entry = (view.stack.last())
        .filter(|entry| !entry.cast_complete && entry.controller == view.viewer)?;
    let handle = entry.spell.as_ref()?;
    work.charge(view.objects.len())?;
    let spell = view
        .objects
        .iter()
        .find(|object| object.handle == *handle)?;
    // CR 119.4, 704.5a: no number read here is more than the cost.
    let life = &view.players.iter().find(|p| p.player == view.viewer)?.life;
    let frail = *life <= cost.total();
    let mut wishes = vec![];
    let mut add = |by: &VisibleObject, (reads, costs_life): (Vec<SpentRead>, bool)| {
        let reads = reads.into_iter().filter(|_| !(costs_life && frail));
        wishes.extend(reads.map(|read| SpentWish {
            by: by.handle.clone(),
            read,
        }));
    };
    let own_cast = |ability: &TriggeredAbility| {
        (ability.condition.event()).is_some_and(|event| {
            (event.alternatives()).any(|event| {
                matches!(event, EventPattern::Cast { spell, .. } if *spell == Pred::source())
            })
        })
    };
    let others = |effect: &StaticEffect| {
        matches!(effect, StaticEffect::EntersWithCounters { affects, .. }
            if *affects != Scope::Source)
    };
    let faces = if spell.face_down {
        vec![]
    } else {
        match object_rows(catalog, spell) {
            Some(ObjectRows::Active(face)) => vec![face],
            Some(ObjectRows::Several(faces)) => faces,
            _ => vec![],
        }
    };
    for face in faces {
        work.charge(1 + face.triggered.len() + face.static_abilities.len())?;
        let own = SpentReader::Spell;
        add(spell, spent_reads(&(&face.spell, &face.modal_spell), own));
        add(
            spell,
            spent_reads(&(&face.activated, &face.mana_abilities), own),
        );
        for ability in &face.triggered {
            if !on_cast(ability) || own_cast(ability) {
                add(spell, spent_reads(ability, own));
            }
        }
        for ability in &face.static_abilities {
            if !others(&ability.effect) {
                add(spell, spent_reads(ability, own));
            }
        }
    }
    let facts = query::in_view(view, spell);
    for holder in &view.objects {
        work.charge(1 + holder.granted_abilities.len())?;
        if holder.zone != Zone::Battlefield
            || holder.phased_out
            || !view.live_turn_order.contains(&holder.controller)
        {
            continue;
        }
        let you = holder.controller;
        let reader = if you == view.viewer {
            SpentReader::Payers
        } else {
            SpentReader::Others
        };
        let sees = |ability: &TriggeredAbility| {
            (ability.condition.event()).is_some_and(|event| {
                (event.alternatives()).any(|event| {
                    matches!(event, EventPattern::Cast { caster, spell, .. }
                        if query::player_in(caster, Some(view.viewer), PlayerView::shown(holder))
                            && query::matches_pred(&facts, you, spell) != Tri::No)
                })
            })
        };
        let rows = object_rows(catalog, holder).filter(|_| !no_mana_text(holder));
        for rows in rows.iter().flat_map(ObjectRows::possible) {
            work.charge(rows.statics.len() + rows.triggered.len())?;
            for ability in cast_triggers(&rows, Some(holder)).filter(|ability| sees(ability)) {
                add(holder, spent_reads(ability, reader));
            }
            for ability in rows
                .statics
                .iter()
                .filter(|ability| others(&ability.effect))
            {
                if let StaticEffect::EntersWithCounters {
                    affects: Scope::Matching { filter, .. },
                    ..
                } = &ability.effect
                    && query::matches_pred(&facts, you, filter) != Tri::No
                {
                    add(holder, spent_reads(ability, reader));
                }
            }
        }
        for grant in &holder.granted_abilities {
            if grant.kind == mtg_view::GrantedAbilityKind::Triggered
                && let Some(GrantedRef::Triggered(ability)) = granted_ability(catalog, grant)
                && sees(ability)
            {
                add(holder, spent_reads(ability, reader));
            }
        }
    }
    Some(wishes)
}

fn count_made(
    catalog: &Catalog,
    view: &PermittedView,
    decision: &Decision<Viewer>,
    work: &mut Work,
) -> Option<MadeMana> {
    if decision.player != view.viewer {
        return None;
    }
    let Shape::Pay {
        step: PayStep::Produce { sources, .. },
        ..
    } = &decision.shape
    else {
        return None;
    };
    work.charge(view.objects.len() + sources.len())?;
    let offers = offered_sources(decision, sources, &objects_by_handle(view)?)?;
    let taps_for_mana = ManaTaps::read(catalog, view, &offers, &[], work)?;
    let mut counted = BTreeMap::new();
    let mut choosing = vec![];
    for (_, object, offer) in &offers {
        // Options that don't tap may cost other things, so only one of them
        // leaves nothing but its mana to choose.
        if offer.options.len() == 1 || offer.options.iter().all(|option| option.taps) {
            choosing.push((*object, *offer));
        }
        for (option, offered) in (0u32..).zip(&offer.options) {
            work.charge(1 + offered.outputs.len() + offered.effects.len())?;
            if !certain(offered) {
                continue;
            }
            for (output, symbols) in (0u32..).zip(&offered.outputs) {
                if symbols.is_empty() {
                    continue;
                }
                let made = taps_for_mana.made(object, symbols, true, work)?.sure;
                if made.symbols != *symbols || !made.asked.is_empty() {
                    counted.insert((offer.candidate, option, output), made);
                }
            }
        }
    }
    if !counted.is_empty() {
        let unsteady = unsteady_sources(&taps_for_mana, &offers, false, false, work)?;
        for (_, object, offer) in &offers {
            counted.retain(|(candidate, option, _), _| {
                *candidate != offer.candidate || !unsteady.contains(&(&object.handle.0, *option))
            });
        }
    }
    let alike = (taps_for_mana.alike(&choosing, work)).unwrap_or_default();
    let asks = counted.values().any(|made| !made.asked.is_empty());
    let colors_matter = asks && taps_for_mana.spent_colors_matter(work).unwrap_or(true);
    Some(MadeMana {
        counted,
        alike,
        colors_matter,
        reads: vec![],
    })
}

/// CR 106.12a-b, 605.4a: what the battlefield does when the viewer taps a
/// permanent for mana, besides that permanent's own ability.
pub(super) struct ManaTaps<'a> {
    pub(super) catalog: &'a Catalog,
    pub(super) view: &'a PermittedView,
    /// The objects some offered option sacrifices, and those that picked
    /// sources' costs take.
    pub(super) departing: Vec<&'a VisibleObject>,
    triggers: Vec<TapTrigger<'a>>,
    /// The viewer's multipliers that surely last the payment.
    factors: Vec<usize>,
    /// Some permanent's text replaces the mana that a tap makes.
    replaced: bool,
    /// What the text of permanents does as a spell is cast.
    casts: Vec<&'a TriggeredAbility>,
    loss: OnceCell<PossibleAbilityLoss<'a>>,
}

/// Whether `option`, which doesn't say which ability it is, may be `ability`
/// by the mana it lists.
fn may_be(option: &ManaOption, ability: &ManaAbility) -> bool {
    let outputs = &option.outputs;
    outputs.is_empty()
        || match ability.production.symbols() {
            Some(symbols) => outputs.iter().all(|output| output == symbols),
            None => {
                let mut listed = BTreeSet::<Color>::new();
                for output in ability.production.outputs() {
                    let Some(colors) = output.colors.listed() else {
                        return true;
                    };
                    listed.extend(colors);
                }
                outputs.iter().flatten().all(|color| listed.contains(color))
            }
        }
}

/// Whether what the ability makes depends on nothing but what lands could
/// produce.
fn reads_only_lands(ability: &ManaAbility) -> bool {
    ability.condition.is_none()
        && ability.production.instead.is_none()
        && ability.production.outputs().all(|output| {
            matches!(output.colors, ManaColors::CouldProduce { .. })
                && output.amount.as_fixed().is_some()
        })
}

pub(super) fn gives_itself_up(option: &ManaOption) -> bool {
    option.effects.iter().any(ManaEffect::takes_source)
}

/// Whether this effect is neither the source's departure nor counters or energy
/// that run out.
pub(super) fn costs_no_object(effect: &ManaEffect) -> bool {
    !effect.takes_source()
        && !matches!(
            effect,
            ManaEffect::RemoveCounters | ManaEffect::Energy { .. }
        )
}

/// Whether `option` surely taps its source, which stays, for mana anything
/// may spend.
pub(super) fn certain(option: &ManaOption) -> bool {
    option.taps && !option.restricted && !gives_itself_up(option)
}

struct TapTrigger<'a> {
    holder: &'a VisibleObject,
    ability: &'a TriggeredAbility,
    /// The holder has one active face.
    one_text: bool,
}

impl<'a> ManaTaps<'a> {
    /// `None` when a permanent's text can't be read. `gone`: what picked
    /// sources' costs take.
    pub(super) fn read(
        catalog: &'a Catalog,
        view: &'a PermittedView,
        offers: &[Offer<'a>],
        gone: &[&'a VisibleObject],
        work: &mut Work,
    ) -> Option<Self> {
        let departing = (offers.iter())
            .filter(|(_, _, offer)| offer.options.iter().any(gives_itself_up))
            .map(|(_, object, _)| *object)
            .chain(gone.iter().copied())
            .collect();
        let mut taps = Self {
            catalog,
            view,
            departing,
            triggers: vec![],
            factors: vec![],
            replaced: false,
            casts: vec![],
            loss: OnceCell::new(),
        };
        for holder in &view.objects {
            work.charge(1)?;
            if holder.zone != Zone::Battlefield
                || holder.phased_out
                || !view.live_turn_order.contains(&holder.controller)
            {
                continue;
            }
            let rows = if no_mana_text(holder) {
                None
            } else {
                Some(object_rows(catalog, holder)?)
            };
            let one_text = rows.as_ref().is_some_and(|rows| rows.mana().is_some());
            for rows in rows.iter().flat_map(|rows| rows.possible()) {
                taps.casts.extend(cast_triggers(&rows, Some(holder)));
                for ability in rows.statics {
                    work.charge(1)?;
                    taps.replaced |= replaces_mana(&ability.effect)
                        && functions_in(ability.functioning_zone, &holder.zone);
                    if let Some(factor) = mana_factor(&ability.effect)
                        && functions_in(ability.functioning_zone, &holder.zone)
                        && holder.controller == view.viewer
                        && one_text
                        && taps.lasts(holder, work)?
                    {
                        taps.factors.extend(factor.to_usize());
                    }
                }
                for ability in rows.triggered {
                    work.charge(1)?;
                    if functions_in(ability.functioning_zone, &holder.zone)
                        && triggers_on_mana_tap(ability, |steps| work.charge(steps))?
                    {
                        taps.triggers.push(TapTrigger {
                            holder,
                            ability,
                            one_text,
                        });
                    }
                }
            }
            for grant in &holder.granted_abilities {
                work.charge(1)?;
                if grant.mana_tap_trigger {
                    let GrantedRef::Triggered(ability) = granted_ability(catalog, grant)? else {
                        return None;
                    };
                    taps.triggers.push(TapTrigger {
                        holder,
                        ability,
                        one_text,
                    });
                }
            }
        }
        Some(taps)
    }

    /// Which of these offers, whose options all tap their source or are but
    /// one, have outputs that nothing visible tells apart but by the symbols
    /// they can pay.
    fn alike(
        &self,
        offers: &[(&VisibleObject, &ManaSource)],
        work: &mut Work,
    ) -> Option<BTreeSet<u32>> {
        let mut alike = BTreeSet::new();
        if self.replaced {
            return Some(alike);
        }
        'offers: for (object, offer) in offers {
            let outputs = || offer.options.iter().flat_map(|option| &option.outputs);
            let count = outputs().count();
            work.charge(1 + count)?;
            if count < 2 {
                continue;
            }
            let types = outputs().flatten().copied().collect();
            // CR 106.12a: they trigger as a permanent is tapped for mana.
            let taps = offer.options.iter().any(|option| option.taps);
            for trigger in self.triggers.iter().filter(|_| taps) {
                if trigger.matches(self.view, object, &types, work)? != Tri::No {
                    continue 'offers;
                }
            }
            alike.insert(offer.candidate);
        }
        if !alike.is_empty() && self.spent_colors_matter(work)? {
            alike.clear();
        }
        Some(alike)
    }

    /// CR 601.2h, 702.44a: whether the colors spent may matter to the spell
    /// being cast, by its own text, that of a card it enters as a copy of, or
    /// an ability that triggers as it is cast. `None` when a text can't be
    /// read.
    fn spent_colors_matter(&self, work: &mut Work) -> Option<bool> {
        let Self { catalog, view, .. } = self;
        let top = view.stack.last().filter(|entry| !entry.cast_complete);
        let Some(spell) = top.and_then(|entry| entry.spell.as_ref()) else {
            return Some(false);
        };
        work.charge(view.objects.len())?;
        let spell = view.objects.iter().find(|object| object.handle == *spell)?;
        if spell.face_down {
            return None;
        }
        let card = catalog.definition_by_oracle_id(spell.values_oracle_id())?;
        let copies = |effect: &StaticEffect| matches!(effect, StaticEffect::EnterAsCopy { .. });
        if definition_faces(std::slice::from_ref(card))
            .any(|face| face.static_abilities.iter().any(|row| copies(&row.effect)))
            || spent_mana_matters(card)
        {
            return Some(true);
        }
        let mut casts = self.casts.clone();
        for rows in emblem_rows(catalog, view, work)? {
            casts.extend(cast_triggers(&rows, None));
        }
        for object in &view.objects {
            work.charge(1 + object.granted_abilities.len())?;
            if !relevant_zone(&object.zone)
                || object.phased_out
                || !view.live_turn_order.contains(&object.controller)
            {
                continue;
            }
            // The text of permanents is read already.
            if object.zone != Zone::Battlefield && !no_mana_text(object) {
                for rows in object_rows(catalog, object)?.possible() {
                    work.charge(rows.statics.len() + rows.triggered.len())?;
                    casts.extend(cast_triggers(&rows, Some(object)));
                }
            }
            for grant in &object.granted_abilities {
                if grant.kind == mtg_view::GrantedAbilityKind::Triggered {
                    let GrantedRef::Triggered(ability) = granted_ability(catalog, grant)? else {
                        return None;
                    };
                    casts.extend(on_cast(ability).then_some(ability));
                }
            }
        }
        work.charge(casts.len())?;
        Some(casts.into_iter().any(spent_mana_matters))
    }

    /// Each offered source and whether an option sacrifices it, and what
    /// picked sources' costs take.
    pub(super) fn leaving(&self, offers: &[Offer<'a>]) -> BTreeMap<&'a String, bool> {
        (offers.iter())
            .map(|(_, object, _)| {
                let leaves = (self.departing.iter()).any(|o| o.handle == object.handle);
                (&object.handle.0, leaves)
            })
            .chain((self.departing.iter()).map(|object| (&object.handle.0, true)))
            .collect()
    }

    /// The offered options whose mana, or index among the source's options, may
    /// follow power or toughness. CR 106.7: one that adds what lands could
    /// produce does once some land's ability does.
    pub(super) fn power_readers(
        &self,
        offers: &[Offer<'a>],
        work: &mut Work,
    ) -> Option<Options<'a>> {
        let Self { catalog, view, .. } = self;
        let mut readers = BTreeSet::new();
        for (_, object, offer) in offers {
            work.charge(1 + object.granted_abilities.len())?;
            let rows = object_rows(catalog, object);
            let printed = (rows.iter().flat_map(ObjectRows::possible)).flat_map(|rows| rows.mana);
            let mut abilities = printed.chain(granted_mana(catalog, object).map(|(_, a)| a));
            let as_lands = |a: &ManaAbility| a.production.reads_lands();
            let mut lands_read = false;
            if abilities.any(as_lands) {
                work.charge(view.objects.len())?;
                lands_read = (view.objects.iter().filter(|o| o.zone == Zone::Battlefield))
                    .filter(|o| {
                        (o.characteristics.as_ref()).is_none_or(|c| c.has_type(CardKind::Land))
                    })
                    .any(|land| reads_power(catalog, land));
            }
            if lands_read || reads_power(catalog, object) {
                let reads = |a: &ManaAbility, _| mana_reads_pt(a) || lands_read && as_lands(a);
                let moved = self.moved_options(object, offer, reads, offer_reads_pt, work)?;
                readers.extend(moved.into_iter().map(|option| (&object.handle.0, option)));
            }
        }
        Some(readers)
    }

    /// The options of `offer` that may be an ability `moves` accepts, told if
    /// it is granted, or whose index may change as one that `gates` accepts
    /// starts or stops being offered. All of them when a text can't be read.
    pub(super) fn moved_options(
        &self,
        object: &VisibleObject,
        offer: &ManaSource,
        moves: impl Fn(&ManaAbility, bool) -> bool,
        gates: impl Fn(&ManaAbility) -> bool,
        work: &mut Work,
    ) -> Option<BTreeSet<u32>> {
        let grants = (object.granted_abilities.iter())
            .filter(|grant| grant.kind == mtg_view::GrantedAbilityKind::Mana);
        let granted: Vec<_> = granted_mana(self.catalog, object).map(|(_, a)| a).collect();
        let printed = object_rows(self.catalog, object).and_then(|rows| rows.mana());
        let count = granted.len() + printed.map_or(0, <[_]>::len);
        work.charge(object.granted_abilities.len() + count * offer.options.len())?;
        let options = || (0u32..).zip(&offer.options);
        let Some(printed) = printed.filter(|_| grants.count() == granted.len()) else {
            return Some(options().map(|(at, _)| at).collect());
        };
        // Options keep the abilities' order, printed ones first; the view
        // doesn't tell the order of the granted ones.
        let shifts_granted = granted.iter().any(|ability| gates(ability));
        let mut shifts = false;
        let mut moved = BTreeSet::new();
        for (ability, is_granted) in (printed.iter().map(|ability| (ability, false)))
            .chain(granted.iter().map(|ability| (*ability, true)))
        {
            shifts |= gates(ability) || is_granted && shifts_granted;
            if shifts || moves(ability, is_granted) {
                let same = options().filter(|(_, option)| may_be(option, ability));
                moved.extend(same.map(|(at, _)| at));
            }
        }
        Some(moved)
    }

    /// Whether a departing object other than `except` may match `filter` on
    /// the battlefield, read for `you`; for `None`, may count for devotion.
    pub(super) fn may_leave(
        &self,
        filter: Option<&Pred>,
        you: PlayerId,
        except: Option<&VisibleObject>,
    ) -> bool {
        self.may_match(&self.departing, filter, you, except)
    }

    /// Whether the picked `option` of `object` may make other mana, or be
    /// lost, once `gone` have left.
    pub(super) fn changes_without(
        &self,
        object: &VisibleObject,
        offer: &ManaSource,
        option: u32,
        gone: &[&VisibleObject],
        work: &mut Work,
    ) -> Option<bool> {
        if gone.is_empty() {
            return Some(false);
        }
        if self.held_by(gone, object, work)? {
            return Some(true);
        }
        let you = self.view.viewer;
        let counts = |filter: Option<&Pred>| self.may_match(gone, filter, you, Some(object));
        // CR 611.3a: a static's grant ends with its holder, and with what
        // gave that holder the static.
        let ends = (object.granted_abilities.iter()).any(|grant| {
            let giver = match &grant.id {
                GrantedAbilityId::Static { grantor, .. } => Some(grantor),
                _ => None,
            };
            let mut holders = giver.into_iter().chain(grant.id.grantor());
            holders.any(|holder| gone.iter().any(|gone| gone.handle == *holder))
        });
        let lands_stay = self.lands_stay(gone, work)?;
        let moves = |ability: &ManaAbility, granted| {
            let same = reads_only_lands(ability) && lands_stay
                || departure_stable(ability, false, &counts);
            granted && ends || !same
        };
        let moved = self.moved_options(object, offer, moves, |_| false, work)?;
        Some(moved.contains(&option))
    }

    /// CR 106.7: whether every land stays, able to produce what it could, once
    /// `gone` have left.
    fn lands_stay(&self, gone: &[&VisibleObject], work: &mut Work) -> Option<bool> {
        for object in gone {
            work.charge(1)?;
            let land = (object.characteristics.as_ref())
                .is_none_or(|characteristics| characteristics.has_type(CardKind::Land));
            let changes = !no_mana_text(object)
                && object_rows(self.catalog, object)
                    .is_none_or(|rows| rows.possible().any(|rows| !rows.statics.is_empty()));
            if land || changes {
                return Some(false);
            }
        }
        for object in &self.view.objects {
            if object.zone == Zone::Battlefield && self.held_by(gone, object, work)? {
                return Some(false);
            }
        }
        Some(true)
    }

    /// As [`Self::may_leave`], of the objects `gone`.
    fn may_match(
        &self,
        gone: &[&VisibleObject],
        filter: Option<&Pred>,
        you: PlayerId,
        except: Option<&VisibleObject>,
    ) -> bool {
        (gone.iter())
            .filter(|departing| except.is_none_or(|object| departing.handle != object.handle))
            .any(|departing| match filter {
                Some(filter) => {
                    query::matches_zone_pred(
                        &query::in_view(self.view, departing),
                        you,
                        &ZoneExpr::Battlefield,
                        filter,
                    ) != query::Tri::No
                }
                None => (departing.characteristics.as_ref()).is_none_or(|c| {
                    c.devotion_symbols(&[Color::W, Color::U, Color::B, Color::R, Color::G]) > 0
                }),
            })
    }

    /// CR 611.2b: whether an effect on `object` may end as another permanent
    /// departs, as control of what it stole does. The view tells what a "for
    /// as long as" reads only in words, so each one counts.
    pub(super) fn held_by_departing(
        &self,
        object: &VisibleObject,
        work: &mut Work,
    ) -> Option<bool> {
        self.held_by(&self.departing, object, work)
    }

    /// As [`Self::held_by_departing`], of the objects `gone`.
    pub(super) fn held_by(
        &self,
        gone: &[&VisibleObject],
        object: &VisibleObject,
        work: &mut Work,
    ) -> Option<bool> {
        if gone.is_empty() {
            return Some(false);
        }
        work.charge(self.view.effects.len())?;
        Some(self.view.effects.iter().any(|effect| {
            let source = (effect.origin.source.as_ref()).and_then(|source| source.current.as_ref());
            matches!(effect.duration, VisibleDuration::AsLongAs { .. })
                && effect.cards.contains(&object.handle)
                && source != Some(&object.handle)
                && (gone.iter()).any(|o| Some(&o.handle) == source)
        }))
    }

    /// Whether the viewer's `holder` surely stays, with its printed text, for
    /// the whole payment.
    fn lasts(&self, holder: &VisibleObject, work: &mut Work) -> Option<bool> {
        Some(
            !(self.departing.iter()).any(|object| object.handle == holder.handle)
                && !self.held_by_departing(holder, work)?
                && (self.loss)
                    .get_or_init(|| possible_ability_loss(self.catalog, self.view))
                    .printed_is_proved(holder),
        )
    }

    /// What is made as `object` is tapped for `symbols`. `certain`: the option
    /// passes [`certain`].
    pub(super) fn made(
        &self,
        object: &VisibleObject,
        symbols: &[Color],
        certain: bool,
        work: &mut Work,
    ) -> Option<Made> {
        let types: BTreeSet<_> = symbols.iter().copied().collect();
        let mut made = symbols.to_vec();
        // CR 106.12b: a multiplier replaces only the tapped permanent's mana.
        for factor in self.factors.iter().filter(|_| certain) {
            if made.len().saturating_mul(*factor) <= MAX_LISTED_MANA {
                made = made.repeat(*factor);
            }
        }
        let (mut waits, mut asks, mut asked) = (false, false, vec![]);
        for trigger in &self.triggers {
            let matched = trigger.matches(self.view, object, &types, work)?;
            if matched == Tri::No {
                continue;
            }
            let Some((player, production)) = trigger.ability.immediate_mana_output() else {
                waits = true;
                continue;
            };
            waits |= step_effects(trigger.ability.immediate_steps()).0 > ManaSteps::Harmless;
            let production = production.bind_color(|link| chosen_color(trigger.holder, link));
            let output = production.outputs().next();
            let colors: Vec<Color> = match output.map(|output| &output.colors) {
                Some(ManaColors::Listed { colors }) => colors.clone(),
                Some(ManaColors::Produced {}) => types.iter().copied().collect(),
                _ => vec![],
            };
            let count = output.and_then(|output| output.amount.as_fixed()?.to_usize());
            let each = output.is_some_and(|output| output.split == ManaSplit::Each);
            let extra = match count {
                Some(count) if (each || colors.len() == 1) && count <= MAX_LISTED_MANA => {
                    Some(colors.repeat(count))
                }
                _ => None,
            };
            asks |= !each && colors.len() != 1;
            // CR 106.1a: how many mana are each named a color of their own.
            let named = match (count, output.map(|output| output.split)) {
                (Some(count), Some(ManaSplit::Combination)) => count.min(MAX_ASKED),
                (Some(1), Some(ManaSplit::One | ManaSplit::Different)) => 1,
                _ => 0,
            };
            // Every other recipient is the player who tapped `object`.
            if certain
                && matched.is_yes()
                && (!player.is_you() || trigger.holder.controller == self.view.viewer)
                && trigger.always_triggers()
                && self.lasts(trigger.holder, work)?
            {
                match extra {
                    Some(extra) => made.extend(extra),
                    None if colors.is_empty() => {}
                    None => asked.extend((0..named).map(|_| AskedMana {
                        by: trigger.holder.handle.clone(),
                        colors: colors.clone(),
                    })),
                }
            }
        }
        work.charge(made.len() + asked.len())?;
        Some(Made {
            sure: SureMana {
                symbols: made,
                asked,
            },
            waits,
            asks,
        })
    }
}

/// What tapping a permanent for mana makes.
pub(super) struct Made {
    pub(super) sure: SureMana,
    /// Whether a trigger waits for the payment to end (CR 603.3).
    pub(super) waits: bool,
    /// Whether a trigger may ask for a color (CR 605.4a).
    pub(super) asks: bool,
}

impl Made {
    /// CR 106.12: mana that nothing was tapped for.
    pub(super) fn plain(symbols: &[Color]) -> Self {
        Self {
            sure: SureMana {
                symbols: symbols.to_vec(),
                asked: vec![],
            },
            waits: false,
            asks: false,
        }
    }
}

impl TapTrigger<'_> {
    /// Whether it triggers each time its event matches, and the event keeps
    /// matching the same permanents through the payment.
    fn always_triggers(&self) -> bool {
        // CR 603.4: a holder already tapped stays so; no mana ability planned
        // here untaps it.
        let tapped = |cond: &mtg_contracts::kir::Cond| {
            self.holder.tapped
                && matches!(cond, mtg_contracts::kir::Cond::Satisfies { object: Ref::Source, filter }
                    if filter.0 == [Atom::Tapped])
        };
        self.one_text
            && (self.ability.condition.intervening_if()).is_none_or(tapped)
            && matches!(&self.ability.condition, TriggerCondition::Event {
                pattern: EventPattern::BecomesTapped { object, .. },
                intervening_if: _,
                match_if: None,
                once_each_turn: false,
                action_once_each_turn: false,
                turn: None,
            } if tap_stable(object, true))
    }

    /// CR 106.12a: whether it triggers as the viewer taps `object` for mana
    /// of these types. The event is matched after the tap.
    fn matches(
        &self,
        view: &PermittedView,
        object: &VisibleObject,
        types: &BTreeSet<Color>,
        work: &mut Work,
    ) -> Option<Tri> {
        let holder = self.holder;
        let players = PlayerView::shown(holder);
        let facts = query::in_view(view, object).after_tap();
        let mut patterns: Vec<_> = self.ability.condition.event().into_iter().collect();
        while let Some(pattern) = patterns.pop() {
            work.charge(1)?;
            let (filter, activator, produced) = match pattern {
                EventPattern::AnyOf { first, second } => {
                    patterns.extend([&**first, &**second]);
                    continue;
                }
                EventPattern::Grouped { pattern, .. } => {
                    patterns.push(pattern);
                    continue;
                }
                EventPattern::BecomesTapped {
                    object,
                    activator: Some(activator),
                    produced,
                    ..
                } => (object, activator, produced),
                _ => continue,
            };
            let named = match produced {
                None => true,
                Some(ProducedType::Is { color }) => types.contains(color),
                Some(ProducedType::Chosen { of }) => (of.answer_link())
                    .and_then(|link| chosen_color(holder, link)?.color())
                    .is_some_and(|color| types.contains(&color)),
            };
            if !named || !query::player_in(activator, Some(view.viewer), players) {
                continue;
            }
            work.charge(filter.0.len())?;
            let known = match facts.copiable() {
                Some(_) => Tri::Yes,
                None => Tri::Unknown,
            };
            let matched = (filter.0.iter())
                .map(|atom| match atom {
                    Atom::Is {
                        object: Ref::AttachedTo,
                    } => (holder.attached_to.as_ref() == Some(&object.handle)).into(),
                    Atom::Is {
                        object: Ref::Source,
                    } => (holder.handle == object.handle).into(),
                    atom => query::matches_atom(&facts, players, atom),
                })
                .fold(known, Tri::and);
            if matched != Tri::No {
                return Some(matched);
            }
        }
        Some(Tri::No)
    }
}

/// The abilities in `rows` that trigger as a spell is cast, those a rule there
/// gives to spells included (CR 702.85c). An emblem is no `holder`.
fn cast_triggers<'a>(
    rows: &AbilityRows<'a>,
    holder: Option<&VisibleObject>,
) -> impl Iterator<Item = &'a TriggeredAbility> {
    let functions = move |zone| holder.is_none_or(|holder| functions_in(zone, &holder.zone));
    let own = (rows.triggered.iter())
        .filter(move |ability| functions(ability.functioning_zone) && on_cast(ability));
    let rules = (rows.statics.iter()).filter(move |row| functions(row.functioning_zone));
    own.chain(rules.filter_map(|row| given_to_spells(&row.effect)))
}

/// CR 106.12b: whether it replaces the mana that some player's taps make.
fn replaces_mana(effect: &StaticEffect) -> bool {
    matches!(
        effect,
        StaticEffect::Rule {
            rule: StaticRule::Replacement {
                replacement: Replacement {
                    event: ReplacedEvent::ProduceMana,
                    ..
                },
            },
            ..
        }
    )
}

/// CR 106.12b: how many times as much mana its controller's taps make.
pub(super) fn mana_factor(effect: &StaticEffect) -> Option<&Quantity> {
    match effect {
        StaticEffect::Rule {
            rule:
                StaticRule::Replacement {
                    replacement:
                        Replacement {
                            event: ReplacedEvent::ProduceMana,
                            change:
                                EventChange::Amount {
                                    change: QuantityModification::Multiply { factor },
                                },
                            ..
                        },
                },
            condition: None,
        } => Some(factor),
        _ => None,
    }
}
