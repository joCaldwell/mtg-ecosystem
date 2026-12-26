//! Viewer-only hints. An announcement is still legal before its payment
//! is known (CR 601.2). An unknown source or quote leaves the card alone.
use super::*;
use chosen_cost::{Bound, bound_short};
use face_down::SpecialActionKind;
use mtg_contracts::mana_spend::payable;

mod drops;
use drops::Reach;

/// What a player could pay one total with. It is an upper bound: each source
/// counts once toward every set of colours that holds one it offers. Overlap
/// (a creature that both convokes and makes mana) can only hide a hint.
struct Purse<'t> {
    txn: &'t RulesTxn,
    player: PlayerId,
    mana: Bound,
    /// CR 702.66a: cards delve could exile.
    grave: usize,
    spend: Option<mtg_contracts::kir::SpendAs>,
}

impl<'t> Purse<'t> {
    fn new(
        txn: &'t RulesTxn,
        player: PlayerId,
        keywords: payments::TapKeywords,
        spend: Option<mtg_contracts::kir::SpendAs>,
        // CR 118.3: the source an activation taps for {T}.
        tapping: Option<ObjectId>,
        supply: &chosen_cost::Supply,
    ) -> Option<Self> {
        let mut waterbend = keywords.waterbend;
        let mut taps = vec![];
        let tapping_only = payments::TapKeywords {
            delve: false,
            ..keywords
        };
        for (id, pays) in payments::tap_candidates_for(txn, player, tapping_only).ok()? {
            if tapping == Some(id) {
                continue;
            }
            // CR 701.67b: taps with no other way to pay stop at its mana.
            if pays.iter().all(|pay| pay.via == TapPayKind::Waterbend) {
                let Some(left) = waterbend.checked_sub(1) else {
                    continue;
                };
                waterbend = left;
            }
            let colors: Vec<_> = (pays.iter())
                .filter_map(|pay| match pay.symbol {
                    CostPart::Color(color) => Some(color),
                    CostPart::Generic | CostPart::Only(_) => None,
                })
                .collect();
            taps.push((id, Bound::tap(&colors)));
        }
        let mana = supply.beside_taps(tapping, taps)?;
        let grave = if keywords.delve {
            txn.graveyard(player).len()
        } else {
            0
        };
        Some(Self {
            txn,
            player,
            mana,
            grave,
            spend,
        })
    }

    /// The bound for the spell or ability being announced.
    fn announced(txn: &'t RulesTxn, entry: &StackInstance) -> Option<Self> {
        let ceiling = chosen_cost::mana_ceiling(txn, entry.controller)?;
        let supply = ceiling.for_use(|| txn.announced_mana_use(entry));
        let tapping = tapped_source(txn, entry)?;
        Self::new(
            txn,
            entry.controller,
            payments::open_tap_keywords(txn, entry).ok()?,
            txn.announced_mana_use(entry).ok()?.spend(),
            tapping,
            &supply,
        )
    }

    /// Whether `total` provably can't be paid.
    fn short(&self, total: &ManaCost) -> Option<bool> {
        let due = payable(total, self.spend);
        short(self.txn, self.player, &due, &self.mana, self.grave)
    }
}

/// [`bound_short`], or no source of `player` is what a part of `cost` asks for
/// (CR 107.4h).
fn short(
    txn: &RulesTxn,
    player: PlayerId,
    cost: &ManaCost,
    mana: &Bound,
    grave: usize,
) -> Option<bool> {
    let asks = cost.asks();
    if asks.is_empty() {
        return bound_short(cost, mana, grave);
    }
    let rules = &txn.state.rules;
    let pool = &rules.players[usize::from(player.0)].mana;
    let mut found = pool
        .iter()
        .fold(SourceMarks::NONE, |found, unit| found.union(unit.kind.from));
    for object in rules.objects.values() {
        let usable = match object.zone {
            Zone::Battlefield => object.controller == player,
            Zone::Hand { owner } | Zone::Graveyard { owner } => owner == player,
            _ => false,
        };
        if usable {
            let source = txn.characteristics(object.id).ok()?;
            found = found.union(SourceMarks::of(&source));
        }
    }
    Some(asks.among(found) != asks || bound_short(cost, mana, grave)?)
}

/// CR 118.3: the source, for an activation that taps it.
fn tapped_source(txn: &RulesTxn, entry: &StackInstance) -> Option<Option<ObjectId>> {
    let taps = entry.kind.activated().is_some()
        && txn.entry_activated(entry).ok()?.cost().terms.taps_source();
    Some(entry.source.filter(|_| taps))
}

/// CR 601.2f: a total `entry` can't go below as `declare` announces it; none
/// when a later choice could lower it by an unknown amount.
fn least_declared(
    txn: &RulesTxn,
    entry: &StackInstance,
    declare: impl FnOnce(&mut Declaration),
) -> Option<ManaCost> {
    let (total, open) = txn.quote_declared(entry, declare).ok()?;
    open.least(total)
}

/// CR 601.2b, 601.2f: the most that objects picked for the extras `entry` may
/// also announce, besides `option`, could take off its generic mana.
fn extras_reduction(
    txn: &RulesTxn,
    entry: &StackInstance,
    option: Option<&cast::OptionRef>,
) -> Option<Quantity> {
    let mut most = Quantity::zero();
    for (key, extra) in txn.offered_optional_costs(entry).ok()? {
        if extra.announced_extra() && option != Some(&key) {
            most.add(&optional_costs::most_reduction(txn, entry, &extra).ok()?);
        }
    }
    Some(most)
}

/// The greatest number up to the search's end that isn't provably `short`,
/// where a greater one costs no less; none when `least` already is short or
/// nothing ends the search.
fn greatest(least: u32, short: impl Fn(u32) -> Option<bool>) -> Option<u32> {
    let mut open = least;
    let mut step = 1u32;
    if short(open)? {
        return None;
    }
    while !short(open + step)? {
        open += step;
        step *= 2;
        if step > 1 << 16 {
            return None;
        }
    }
    while step > 1 {
        step /= 2;
        if !short(open + step)? {
            open += step;
        }
    }
    Some(open)
}

/// CR 601.2h, 702.33c: the most times the mana could pay for repeating this
/// option, and at least one: a first payment is offered, and marked, like any
/// other option. None when another choice could still lower the total.
pub(in crate::engine) fn most_payments(
    txn: &RulesTxn,
    entry: &StackInstance,
    option: &cast::OptionRef,
) -> Option<u32> {
    if txn.offers_alternative(entry).ok()? || !extras_reduction(txn, entry, Some(option))?.is_zero()
    {
        return None;
    }
    let purse = Purse::announced(txn, entry)?;
    let short = |times| {
        let row = ChosenOption {
            times,
            ..ChosenOption::once(option.clone())
        };
        let (total, open) = txn
            .quote_declared(entry, |declared| declared.options = Some(vec![row]))
            .ok()?;
        (open <= costs::OpenCut::Rise).then(|| purse.short(&total))?
    };
    if short(1)? {
        Some(1)
    } else {
        greatest(1, short)
    }
}

/// CR 119.4, 601.2g-h: whether no mana ability could still let `player` pay
/// this life.
fn life_short(txn: &RulesTxn, player: PlayerId, life: &Quantity) -> Option<bool> {
    Some(!chosen_cost::life_in_reach(txn, player, life, true).ok()?)
}

/// CR 107.4e-f, 601.2b: whether the total as `declare` announces it provably
/// can't be paid with any of these hybrid `outcomes`.
fn outcomes_short(
    txn: &RulesTxn,
    entry: &StackInstance,
    purse: &Purse,
    outcomes: &[mtg_contracts::HybridOutcome],
    declare: impl Fn(&mut Declaration),
) -> Option<bool> {
    for outcome in outcomes {
        if life_short(txn, entry.controller, &outcome.life)? {
            continue;
        }
        let least = least_declared(txn, entry, |declared| {
            declare(declared);
            declared.hybrid.clone_from(&outcome.payments);
        })?;
        if !purse.short(&least)? {
            return Some(false);
        }
    }
    Some(true)
}

/// CR 107.3a, 601.2f: the greatest X the mana could pay for, where X is in
/// the cost and no later choice lowers the total.
fn highest_x(txn: &RulesTxn, d: &Decision<Rules>) -> Option<ManaHint> {
    let Shape::Number { min, .. } = &d.shape else {
        return None;
    };
    let entry = txn.top().ok()?;
    if !entry.kind.is_spell() && entry.payment.lock.is_none() {
        let ability = txn.entry_activated(entry).ok()?;
        let source = entry.source_id().ok()?;
        let change = txn.activation_cost_lock(source, entry.controller, Some(ability), &[]);
        if !matches!(
            change,
            Ok((None, costs::OpenCut::None | costs::OpenCut::Rise))
        ) {
            return None;
        }
    }
    let purse = Purse::announced(txn, entry)?;
    let hybrid = txn.entry_hybrid_symbols(entry).ok()?;
    let outcomes = mtg_contracts::hybrid_outcomes(&hybrid).ok()?;
    let highest = greatest(u32::try_from(min.to_usize()?).ok()?, |x| {
        outcomes_short(txn, entry, &purse, &outcomes, |declared| {
            declared.x = Some(i64::from(x).into());
        })
    })?;
    Some(ManaHint::HighestX {
        x: i64::from(highest).into(),
    })
}

/// CR 118.12: whether no way to accept this offer to pay mana could be paid.
/// `cost` is the least it asks: a chosen X counts as 0, and each hybrid
/// outcome adds its symbol.
fn offer_short(txn: &RulesTxn, d: &Decision<Rules>, cost: &ManaCost) -> Option<bool> {
    let mana = &chosen_cost::mana_ceiling(txn, d.player)?
        .for_use(|| payments::payment_use(txn))
        .all;
    for candidate in &d.candidates {
        let mut total = cost.clone();
        match candidate {
            Candidate::Flag {
                flag: Flag::Decline,
            } => continue,
            Candidate::CostOutcome { cost, .. } => total.colored.extend(&cost.colored),
            _ => {}
        }
        if !short(txn, d.player, &total, mana, 0)? {
            return Some(false);
        }
    }
    Some(true)
}

pub(super) fn mana_hint(txn: &RulesTxn, d: &Decision<Rules>) -> Option<ManaHint> {
    let player = d.player;
    if let Shape::Pay { cost, .. } = &d.shape {
        // CR 605.3a, 608.2g: the payment belongs to the player asked,
        // even during resolution. Only what is being announced can use its
        // tap keywords, delve or waterbend cost.
        let announced = match (&d.reason, &txn.state.rules.frame) {
            (Reason::Mana { source: None }, Frame::Mana { cast }) => {
                let staged = cast.tap_payment.iter().flatten();
                Some(
                    staged
                        .filter(|(_, pay)| pay.via == TapPayKind::Delve)
                        .count(),
                )
            }
            _ => None,
        };
        let use_on = payments::payment_use(txn).ok()?;
        let spend = use_on.spend();
        let supply = chosen_cost::mana_ceiling(txn, player)?.for_use(|| Ok(use_on));
        let insufficient = if let Some(delved) = announced {
            let entry = txn.top().ok()?;
            let keywords = payments::entry_tap_keywords(txn, entry).ok()?;
            let tapping = tapped_source(txn, entry)?;
            let mut purse = Purse::new(txn, player, keywords, spend, tapping, &supply)?;
            // `cost` no longer holds what those pay.
            purse.grave = purse.grave.saturating_sub(delved);
            purse.short(cost)?
        } else {
            short(txn, player, cost, &supply.all, 0)?
        };
        return insufficient.then_some(ManaHint::Insufficient);
    }
    let offering = match (&d.reason, &txn.state.rules.frame) {
        (Reason::ManaCostChoices, Frame::HybridCost { cast }) => {
            return cost_outcomes(txn, d, cast);
        }
        (Reason::AdditionalCosts, Frame::AdditionalCosts { .. }) => {
            return options_short(txn, d);
        }
        (Reason::Targets { .. }, Frame::Targets { .. }) => return targets_short(txn, d),
        (Reason::AnnounceX, Frame::AnnounceX { .. }) => return highest_x(txn, d),
        (Reason::OptionalEffect, Frame::Paying { payment }) => {
            return offer_short(txn, d, &payment.due())?.then_some(ManaHint::Insufficient);
        }
        // CR 608.2g: a resolving instruction offers these casts.
        (Reason::OptionalEffect, Frame::Kernel { task }) if task.has_play_choice() => Some(task),
        (Reason::Priority, _) => None,
        _ => return None,
    };
    let ceiling = chosen_cost::mana_ceiling(txn, player)?;
    let reach = Reach::of(txn, player).ok()?;
    let candidates: Vec<_> = d
        .candidates
        .iter()
        .enumerate()
        .filter_map(|(i, c)| {
            let Candidate::Action { action } = c else {
                return None;
            };
            if let Action::ActivateAbility { object, ability } = action {
                let activated = txn.object_activated(*object, *ability).ok()?;
                let (cost, open) = txn.activation_bound(*object, player, activated).ok()??;
                let open = drops::both(open, reach.activation_cut(*object, activated)?);
                let cost = open.least(cost)?;
                let marks = payments::CostMarks::of(&cost).with_x(activated.cost().xs() > 0);
                let use_on = payments::ManaUse::activation(
                    txn,
                    player,
                    *object,
                    None,
                    activated.keyword,
                    marks,
                )
                .ok()?;
                let spend = use_on.spend();
                let supply = ceiling.for_use(|| Ok(use_on));
                let tapping = activated.cost().terms.taps_source().then_some(*object);
                let ways = payments::activation_tap_keywords(activated);
                let purse = Purse::new(txn, player, ways, spend, tapping, &supply)?;
                return purse.short(&cost)?.then_some(i as u32);
            }
            // CR 116.2: the quote leaves out hybrid and Phyrexian symbols,
            // so it can only be too low.
            let special = match *action {
                Action::TurnFaceUp { object, route } => {
                    Some((SpecialActionKind::TurnFaceUp { route }, object))
                }
                Action::ExileFromHand { card } => Some((SpecialActionKind::ExileFromHand, card)),
                Action::UnlockDoor { permanent, half } => {
                    Some((SpecialActionKind::Unlock { half }, permanent))
                }
                _ => None,
            };
            if let Some((kind, object)) = special {
                let cost = txn.special_action_cost(kind, player, object).ok()?;
                let mana = cost.mana?;
                let marks = payments::CostMarks::of(&mana.base).with_x(mana.xs > 0);
                let use_on = payments::ManaUse::special(txn, player, kind, object, marks).ok()?;
                let due = use_on.due(&mana.base);
                let supply = ceiling.for_use(|| Ok(use_on));
                return short(txn, player, &due, &supply.all, 0)?.then_some(i as u32);
            }
            let cast = proposals::CastAction::of(action, |object| Ok(*object)).ok()??;
            let ways = match offering {
                Some(task) => proposals::propose_offered(txn, task, cast),
                None => proposals::propose(txn, player, cast, proposals::Prices::All),
            };
            cast_short(txn, player, (&ceiling, &reach), ways.ok()?)?.then_some(i as u32)
        })
        .collect();
    (!candidates.is_empty()).then_some(ManaHint::ShortCasts {
        candidates,
        none_short: false,
    })
}

/// CR 601.2c, 601.2f: the targets whose total provably can't be paid.
fn targets_short(txn: &RulesTxn, d: &Decision<Rules>) -> Option<ManaHint> {
    let prices = txn.target_prices(d).ok()?;
    if prices.is_empty() {
        return None;
    }
    let purse = Purse::announced(txn, txn.top().ok()?)?;
    let candidates: Vec<_> = (0..)
        .zip(prices)
        .filter_map(|(i, (total, open))| purse.short(&open.least(total)?)?.then_some(i))
        .collect();
    (!candidates.is_empty()).then_some(ManaHint::ShortCasts {
        candidates,
        none_short: false,
    })
}

/// CR 601.2b, 601.2f, 118.9: the options, and choosing none of them, that
/// provably can't be paid.
fn options_short(txn: &RulesTxn, d: &Decision<Rules>) -> Option<ManaHint> {
    let entry = txn.top().ok()?;
    let purse = Purse::announced(txn, entry)?;
    let candidates = short_options(txn, entry, &purse).unwrap_or_default();
    let none_short = no_option_short(txn, d, entry, &purse).unwrap_or(false);
    (none_short || !candidates.is_empty()).then_some(ManaHint::ShortCasts {
        candidates,
        none_short,
    })
}

/// Each option whose total, with nothing else announced but what lowers it,
/// provably can't be paid: every alternative, and the extras when no
/// alternative could stand in for the mana cost beside them.
fn short_options(txn: &RulesTxn, entry: &StackInstance, purse: &Purse) -> Option<Vec<u32>> {
    let alternatives = txn.offers_alternative(entry).ok()?;
    let mut short = vec![];
    for (i, (key, option)) in (0..).zip(txn.offered_optional_costs(entry).ok()?) {
        if !option.alternative() && alternatives || option.cost().mana.is_none() {
            continue;
        }
        let mut declared = entry.declaration.clone();
        declared.options = Some(vec![ChosenOption::once(key.clone())]);
        // CR 702.103b: the Aura has its own mana and tap keywords.
        let aura = optional_costs::as_announced(txn, entry, &declared).ok()?;
        let aura = match &aura {
            Some(aura) => Some(Purse::announced(aura, aura.top().ok()?)?),
            None => None,
        };
        let (total, open) = txn.quote_declared(entry, |own| *own = declared).ok()?;
        let open = open.and(&extras_reduction(txn, entry, Some(&key))?);
        if let Some(least) = open.least(total)
            && aura.as_ref().unwrap_or(purse).short(&least)?
        {
            short.push(i);
        }
    }
    Some(short)
}

/// Whether choosing no option is legal and its total provably can't be paid.
/// CR 107.3a, 202.3e: none while an X is open, since a greater mana value can
/// cost less.
fn no_option_short(
    txn: &RulesTxn,
    d: &Decision<Rules>,
    entry: &StackInstance,
    purse: &Purse,
) -> Option<bool> {
    let Shape::Pick { slots, .. } = &d.shape else {
        return None;
    };
    let picks = vec![vec![]; slots.len()];
    d.shape.check(&Answer::Pick { picks }).ok()?;
    let definition = txn.stack_definition(entry).ok()?;
    if definition.required_costs_announce_x() || costs::entry_symbols(txn, entry).ok()?.x > 0 {
        return None;
    }
    let hybrid = txn.entry_hybrid_symbols(entry).ok()?;
    let outcomes = mtg_contracts::hybrid_outcomes(&hybrid).ok()?;
    outcomes_short(txn, entry, purse, &outcomes, |declared| {
        declared.options = Some(vec![]);
    })
}

/// CR 601.2b, 601.2f, 118.9: whether every way to pay for this offered cast
/// is short.
fn cast_short(
    txn: &RulesTxn,
    player: PlayerId,
    (ceiling, reach): (&chosen_cost::ManaCeiling, &Reach<'_>),
    ways: proposals::Ways,
) -> Option<bool> {
    let cast = ways.0.clone();
    if !casting::route_life_payable(txn, &cast, true).ok()? {
        return Some(true);
    }
    let source = cast.source();
    // CR 601.2c, 601.2f: targets are announced before the total, so a
    // reduction that counts them can still drop this bound. A face-down spell
    // has no targets (CR 708.4).
    let targets = match cast.face_down {
        true => costs::OpenCut::None,
        false => (txn.open_target_cut(source, player, cast.cast_from)).ok()?,
    };
    let def = txn.proposal_definition(source, cast.face_down).ok()?;
    if reach.opens_way(def) {
        return None;
    }
    // CR 601.2a-b, 601.2f: so can one that reads what a cost option takes,
    // picked and measured once the card has left its zone.
    let announced = match (def.keyed_cast_options()).any(|(_, option)| option.less.is_some()) {
        true => {
            let mut fork = txn.fork();
            fork.begin_spell_announcement(cast.clone(), None).ok()?;
            Some(fork)
        }
        false => None,
    };
    let purse = |object: &Object| {
        let (face, card) = ((cast.face, cast.face_down), cast.original_object);
        let printed = &def.characteristics;
        let spell = casting::proposal_values(txn, object, face.0, face.1, player, printed).ok()?;
        let proposed = Object {
            id: source,
            controller: player,
            face_down: FaceDown::cast(txn, card.card, cast.face_down).ok()?,
            ..object.clone()
        };
        let cut = reach.cast_cut(&proposed, &spell, def)?;
        // CR 611.2f, 611.3a: the tap keywords it would have as cast now.
        let keywords = payments::proposed_tap_keywords(txn, player, card, def, &spell).ok()?;
        let use_on = payments::ManaUse::proposed(txn, &cast, object, def).ok()?;
        let spend = use_on.spend();
        let supply = ceiling.for_use(|| Ok(use_on));
        let mut purse = Purse::new(txn, player, keywords, spend, None, &supply)?;
        if def.delve {
            purse.grave += reach.buried(&mtg_contracts::kir::Pred(vec![]))?;
        }
        Some((purse, cut))
    };
    let object = txn.current(cast.original_object).ok()?;
    let plain = purse(object)?;
    // CR 106.6, 702.103b: some mana can be for the Aura alone, or not for it.
    let aura = attachments::as_bestowed(object, def).map(|aura| purse(&aura));
    for way in proposals::ways_of(txn, ways).ok()? {
        let (purse, cut) = match way.makes_aura(def) {
            true => aura.as_ref()?.as_ref()?,
            false => &plain,
        };
        let mut open = targets.clone();
        if let Some(txn) = &announced {
            let needs = way.needs.as_ref();
            let row = needs.cloned().map(ChosenOption::once);
            let entry = txn.top().ok()?;
            let quoted = txn.quote_declared(entry, |declared| {
                declared.options = Some(row.into_iter().collect());
            });
            let picks = quoted.ok()?.1.and(&extras_reduction(txn, entry, needs)?);
            open = open.max(picks);
            let paid = (casting::opened_graveyard(txn, entry).into_iter())
                .chain(needs.and_then(|option| option.resolve(def)))
                .chain(
                    def.cast_options
                        .iter()
                        .filter(|option| option.announced_extra()),
                );
            for option in paid {
                if optional_costs::reduction_may_rise(txn, entry, option).ok()? {
                    open = open.max(costs::OpenCut::Generic);
                }
            }
        }
        open = drops::both(open, cut.clone());
        for outcome in proposals::symbol_ways(txn, &way).ok()? {
            let declared = Declaration::announcing([], None, &outcome.payments);
            if !life_short(txn, player, &outcome.life)?
                && !purse.short(&open.least(txn.quote(&way, &declared).ok()?)?)?
            {
                return Some(false);
            }
        }
    }
    Some(true)
}

/// CR 601.2b, 601.2f, 119.4: the announced outcomes the bound proves this
/// player can't pay, and, for a cancellable spell, the one the host may
/// announce: it pays no life, and it is the one left when every other is
/// short, or the choice is one of colors that no text can read.
fn cost_outcomes(txn: &RulesTxn, d: &Decision<Rules>, cast: &Casting) -> Option<ManaHint> {
    let player = d.player;
    let entry = txn.top().ok()?;
    let purse = Purse::announced(txn, entry)?;
    let outcomes = mtg_contracts::hybrid_outcomes(&txn.entry_hybrid_symbols(entry).ok()?).ok()?;
    let mut short = vec![];
    let mut open = vec![];
    let mut free = true;
    for (i, candidate) in d.candidates.iter().enumerate() {
        let Candidate::CostOutcome { cost, life } = candidate else {
            return None;
        };
        let outcome = outcomes
            .iter()
            .find(|o| &o.cost == cost && &o.life == life)?;
        let quoted = txn.quote_declared(entry, |declared| {
            declared.hybrid.clone_from(&outcome.payments);
        });
        let (least, total) = match quoted {
            Ok((total, cut)) => {
                let known = (cut <= costs::OpenCut::Rise).then(|| total.clone());
                (cut.least(total), known)
            }
            Err(_) => (None, None),
        };
        let unpaid = match least {
            Some(least) => purse.short(&least)?,
            None => false,
        };
        if life_short(txn, player, life)? || unpaid {
            short.push(i as u32);
        } else {
            free &= *life == Quantity::zero();
            open.push((i as u32, total));
        }
    }
    // CR 107.4f: a two-color Phyrexian symbol can't be turned while paying.
    let turns = (txn.entry_hybrid_symbols(entry).ok()?.iter()).all(|symbol| {
        symbol.colors.len() < 3 || !symbol.colors.contains(&HybridPayment::PayTwoLife)
    });
    let announce = match open.as_slice() {
        _ if !free || !cast.origin.is_spell() || !txn.cancellable(player).ok()? => None,
        [(i, _)] => Some(*i),
        _ if turns => any_colors(txn, player, &purse, &open),
        _ => None,
    };
    Some(ManaHint::CostOutcomes { short, announce })
}

/// CR 601.2f, 107.4e: of `open` outcomes whose totals differ only in color,
/// which no text can read, the one that takes the most floating mana, then
/// leaves the most of the color it leaves least of. What a source charges for
/// a color is no reason to ask: the player turns each symbol until mana is made.
/// None when no tap or floating mana of a rule can turn it for them.
fn any_colors(
    txn: &RulesTxn,
    player: PlayerId,
    purse: &Purse,
    open: &[(u32, Option<ManaCost>)],
) -> Option<u32> {
    let totals = (open.iter())
        .map(|(i, total)| Some((*i, total.as_ref()?)))
        .collect::<Option<Vec<_>>>()?;
    let (_, first) = totals.first()?;
    // CR 118.7c: a reduction of colored mana can leave one outcome cheaper.
    let alike = |total: &ManaCost| {
        (&total.generic, total.colored.len(), &total.parts)
            == (&first.generic, first.colored.len(), &first.parts)
    };
    if !totals.iter().all(|(_, total)| alike(total)) || spent_colors_read(txn, player)? {
        return None;
    }
    let asks = |total: &ManaCost, color| total.colored.iter().filter(|c| **c == color).count();
    let varies = |color: Color| {
        totals
            .iter()
            .any(|(_, t)| asks(t, color) != asks(first, color))
    };
    let pool = &txn.state.rules.players[usize::from(player.0)].mana;
    // CR 106.6: the table turns no symbol to restricted mana that floats.
    if (pool.iter()).any(|unit| unit.kind.rule.is_some() && varies(unit.kind.color)) {
        return None;
    }
    // CR 702.51a: nor does tapping a creature turn one.
    let keywords = payments::open_tap_keywords(txn, txn.top().ok()?).ok()?;
    let taps = payments::tap_candidates_for(txn, player, keywords).ok()?;
    if (taps.iter().flat_map(|(_, pays)| pays))
        .any(|pay| matches!(pay.symbol, CostPart::Color(color) if varies(color)))
    {
        return None;
    }
    let floating = |total: &ManaCost| -> usize {
        let taken = |unit: &mtg_contracts::ManaUnit| {
            asks(total, unit.kind.color).min(unit.amount.to_usize().unwrap_or(usize::MAX))
        };
        pool.iter().map(taken).sum()
    };
    // The first of equals, as the question lists them.
    totals
        .into_iter()
        .rev()
        .max_by_key(|(_, total)| (floating(total), purse.mana.spare(&total.colored)))
        .map(|(i, _)| i)
}

/// CR 400.7d, 601.2h: whether a text on an object other than the spell being
/// cast may ask which mana pays for that spell. What it asks about its own
/// cast is already paid.
fn reads_others_mana(text: &Definition) -> bool {
    use crate::query::production::{given_to_spells, on_cast, spent_mana_matters};
    use mtg_contracts::kir::{Change, Lasting, Scope};
    use mtg_contracts::names_spent_mana_of_casts;
    let triggered = text.triggered.iter().any(|ability| {
        spent_mana_matters(ability) && (on_cast(ability) || names_spent_mana_of_casts(ability))
    });
    // A static reads another's cast where it gives a text away, or counts for
    // other entrants by what each was paid with (CR 614.12).
    let shared = |effect: &StaticEffect| match effect {
        StaticEffect::Continuous(Lasting { changes, .. }) => (changes.iter())
            .any(|c| matches!(c, Change::GrantAbility { .. } | Change::AbilitiesOf { .. })),
        StaticEffect::EntersWithCounters { affects, .. } => !matches!(affects, Scope::Source),
        effect => given_to_spells(effect).is_some(),
    };
    triggered
        || text.static_abilities.iter().any(|ability| {
            spent_mana_matters(ability)
                && (shared(&ability.effect) || names_spent_mana_of_casts(ability))
        })
}

/// CR 601.2h, 702.44a: whether a text this player can read may ask which
/// colors pay for the spell on top. None when a text can't be read.
fn spent_colors_read(txn: &RulesTxn, player: PlayerId) -> Option<bool> {
    use crate::query::production::spent_mana_matters;
    let rules = &txn.state.rules;
    let spell = txn.stack_definition(txn.top().ok()?).ok()?;
    let copies = |effect: &StaticEffect| matches!(effect, StaticEffect::EnterAsCopy { .. });
    if spent_mana_matters(spell) || (spell.static_abilities.iter()).any(|row| copies(&row.effect)) {
        return Some(true);
    }
    for object in rules.objects.values() {
        // Its own text can't be told from outside (CR 708.2).
        if !txn.visible_to(player, object) || object.face_down.is_some() {
            continue;
        }
        let text = txn.copiable_definition(object.id).ok()?;
        if reads_others_mana(text) {
            return Some(true);
        }
    }
    for held in txn
        .own_statics(Some(&[]), false)
        .chain(txn.given_statics().ok()?)
    {
        if spent_mana_matters(held.effect()) {
            return Some(true);
        }
    }
    let lasting = rules.effects.iter().map(|effect| &effect.kind);
    Some(lasting.into_iter().any(spent_mana_matters))
}
