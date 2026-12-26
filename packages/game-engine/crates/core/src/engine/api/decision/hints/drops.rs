//! CR 601.2f-g, 602.2b, 605.3a: how much lower a cost could be once the
//! player has used mana abilities before the cast or activation. They have the
//! mana, and what they gave up can change what a cost counts.
use super::*;
use crate::query::production::{
    admits_noncreature, damage_moves_counters, moves_no_counter, own_change, tap_stable,
};
use costs::OpenCut;
use effects::{Facts, ReadAt};
use mtg_contracts::CostTerm;
use mtg_contracts::kir::{
    Amount, Atom, Change, Cond, CostChange, DistinctCharacteristic, HistoryEvent, Lasting,
    ManaChange, Node, Pred, Priced, Rule, Scope, SetExpr, Stat, StaticEffect, Until, Verb,
    ZoneExpr,
};

/// This cut and `other` together.
pub(super) fn both(cut: OpenCut, other: OpenCut) -> OpenCut {
    match other {
        OpenCut::UpTo(less) => cut.and(&less),
        other => cut.max(other),
    }
}

/// What the mana abilities a player controls could change.
pub(super) struct Reach<'t> {
    txn: &'t RulesTxn,
    player: PlayerId,
    /// The permanents they could take off the battlefield.
    leaving: BTreeSet<ObjectId>,
    /// The cards they could put into a graveyard.
    buried: BTreeSet<ObjectId>,
    counters: bool,
    /// Whether one deals damage, gains life or returns a card to a hand.
    hurts: bool,
    gains: bool,
    returns: bool,
    /// Whether one does more than tap its source for mana.
    acts: bool,
    /// CR 702.103f: a bestowed Aura is a creature once what it enchants left.
    bestowed: bool,
    /// CR 611.3a, 704.5f: whether what a continuous effect changes could be
    /// different, or a creature could die, once they are used.
    ripples: bool,
}

impl<'t> Reach<'t> {
    pub(super) fn of(txn: &'t RulesTxn, player: PlayerId) -> Result<Self, String> {
        let mut reach = Self {
            txn,
            player,
            leaving: BTreeSet::new(),
            buried: BTreeSet::new(),
            counters: false,
            hurts: false,
            gains: false,
            returns: false,
            acts: false,
            bestowed: false,
            ripples: false,
        };
        for object in (txn.state.rules.objects.values())
            .filter(|o| o.present_on_battlefield() && o.controller == player)
        {
            reach.bestowed |= object.bestowed;
            for (slot, ability) in txn.current_mana_abilities(object.id)? {
                let taps = ability.taps_source();
                // CR 602.5b: used up, or not in this turn or phase.
                if taps && object.tapped
                    || txn.mana_uses_left(object.id, slot, &ability) == Some(0)
                    || (ability.window.as_ref())
                        .is_some_and(|window| !play_window::open(txn, player, window))
                {
                    continue;
                }
                // CR 605.1: its mana comes before the announcement, where the
                // ceiling of a payment doesn't count it.
                if ability.timing.is_some()
                    && (txn.validate_new_mana_costs(player, object.id, slot)).is_ok()
                {
                    return Err("mana made only with priority".into());
                }
                reach.counters |= !moves_no_counter(&ability.cost().terms);
                reach.steps(Some(object.id), ability.instructions())?;
                for term in &ability.cost().terms {
                    let (action, taken) = match term {
                        CostTerm::Tap => continue,
                        CostTerm::The { act, .. } => (Some(*act), vec![object.id]),
                        CostTerm::Things(cost) => {
                            let own = txn.eligible_cost_objects(player, object.id, cost, taps);
                            (Some(cost.act), own?)
                        }
                        _ => (None, vec![]),
                    };
                    reach.acts = true;
                    if let Some(action) = action {
                        reach.takes(action, &taken)?;
                    }
                }
            }
        }
        // CR 605.4a: a mana trigger does its steps at once too.
        for object in (txn.state.rules.objects.values()).filter(|o| o.present_on_battlefield()) {
            for held in txn.object_triggered_abilities(object.id)? {
                reach.steps(None, held.definition.immediate_steps())?;
            }
        }
        if reach.acts {
            reach.follow()?;
        }
        Ok(reach)
    }

    /// CR 605.3b: what the steps after the mana do, `own` the source of the
    /// ability they belong to; an error for one that could do anything else.
    fn steps(
        &mut self,
        own: Option<ObjectId>,
        steps: &[mtg_contracts::Instruction],
    ) -> Result<(), String> {
        use mtg_contracts::kir::{Deed, Ref, Rule, visit_verbs};
        let source = SetExpr::One {
            object: Ref::Source,
        };
        let (mut leaves, mut known) = (false, true);
        for mtg_contracts::Instruction::Kernel { node, .. } in steps {
            self.acts = true;
            // CR 603.7: it waits until the payment is over.
            if matches!(node, Node::Delayed { .. }) {
                continue;
            }
            visit_verbs(node, &mut |verb| match verb {
                Verb::GainLife { .. } => self.gains = true,
                Verb::Damage { .. } | Verb::LoseLife { .. } => self.hurts = true,
                Verb::PutCounters { .. } => self.counters = true,
                Verb::Sacrifice { what, .. } if *what == source => leaves = true,
                Verb::InstallRule {
                    rule:
                        Rule::Cant {
                            deed: Deed::UntapInStep { .. },
                            ..
                        },
                    ..
                } => {}
                _ => known = false,
            });
        }
        if !known || leaves && own.is_none() {
            return Err("a mana ability's steps could change anything".into());
        }
        match own.filter(|_| leaves) {
            Some(source) => self.takes(Act::Sacrifice, &[source]),
            None => Ok(()),
        }
    }

    /// What goes along with the permanents that leave.
    fn follow(&mut self) -> Result<(), String> {
        let txn = self.txn;
        let rules = &txn.state.rules;
        let board = || (rules.objects.values()).filter(|o| o.present_on_battlefield());
        // CR 704.5m: an Aura whose host left. A bestowed one stays, for the
        // next such ability to take.
        for object in board() {
            if let Some(AttachmentHost::Object(host)) = object.attached_to
                && self.leaving.contains(&host)
                && (txn.physical_definition(object.id.card))
                    .map_or(true, |c| c.characteristics.has_type(CardKind::Enchantment))
            {
                self.leaving.insert(object.id);
                self.buried.insert(object.id);
            }
        }
        // CR 614.9: a creature can take the damage a mana ability deals.
        self.ripples = self.counters
            || (rules.effects.iter()).any(|effect| {
                matches!(effect.duration.until, Until::AsLongAs { .. })
                    || self.hurts && matches!(effect.kind, ResolvedEffectKind::Replacement { .. })
            });
        for object in board() {
            let statics = txn.statics_in(object, FunctioningZone::Battlefield)?;
            // CR 604.3a: what defines its own size functions in every zone.
            let sizes = txn.statics_in(object, FunctioningZone::Any)?;
            self.ripples |= (statics.chain(sizes)).any(|effect| self.ripple(object, effect));
        }
        Ok(())
    }

    fn ripple(&self, holder: &Object, effect: &StaticEffect) -> bool {
        let moves = |toughness: &Amount| toughness.as_fixed().is_none();
        match effect {
            effect if self.hurts && damage_moves_counters(effect) => true,
            StaticEffect::DefinePowerToughness { toughness, .. } => {
                toughness.as_ref().is_some_and(moves)
            }
            StaticEffect::Continuous(Lasting { hold, changes }) => {
                self.leaving.contains(&holder.id)
                    || hold.condition.is_some() && own_change(effect, self.counters).is_none()
                    || changes.iter().any(|change| match change {
                        Change::PowerToughness { toughness, .. } => moves(toughness),
                        Change::SetPowerToughness { toughness, .. } => {
                            toughness.as_ref().is_some_and(moves)
                        }
                        _ => false,
                    })
            }
            _ => false,
        }
    }

    fn takes(&mut self, action: Act, taken: &[ObjectId]) -> Result<(), String> {
        use Act::{Discard, Exile, Return, Sacrifice};
        self.returns |= action == Return;
        match action {
            Discard => self.buried.extend(taken),
            Sacrifice => {
                self.leaving.extend(taken);
                for &id in taken {
                    let object = self.txn.current(id)?;
                    // CR 111.7: a token is gone before the next cast.
                    if !self.txn.is_token_card(object.components()) || object.components().len() > 1
                    {
                        self.buried.extend(object.components());
                    }
                }
            }
            Return => self.leaving.extend(taken),
            Exile => {
                let permanent = |id: &&ObjectId| self.txn.is_battlefield_object(**id);
                self.leaving.extend(taken.iter().filter(permanent));
            }
            Act::Behold | Act::Exert | Act::Reveal | Act::Tap | Act::Unattach | Act::Untap => {}
        }
        Ok(())
    }

    /// How many cards could join those a graveyard count takes; none when
    /// nothing bounds them.
    pub(super) fn buried(&self, filter: &Pred) -> Option<usize> {
        let fits = |id: &&ObjectId| {
            filter.0.iter().all(|atom| match atom {
                Atom::Type { kind } => (self.txn.physical_definition(id.card))
                    .map_or(true, |card| card.characteristics.has_type(*kind)),
                _ => true,
            })
        };
        (!self.ripples).then(|| self.buried.iter().filter(fits).count())
    }

    /// Whether no permanent could begin to match; each could still leave.
    fn steady(&self, filter: &Pred) -> bool {
        fn reads_taps(filter: &Pred) -> bool {
            filter.0.iter().any(|atom| match atom {
                Atom::Tapped | Atom::Untapped => true,
                atom => atom.parts().iter().any(reads_taps),
            })
        }
        !self.ripples
            && !reads_taps(filter)
            && !filter.needs().stats
            && (!self.acts || tap_stable(filter, self.counters))
            && (self.leaving.is_empty() || !self.bestowed && !admits_noncreature(filter))
    }

    /// CR 107.1b: whether a creature takes from a total of power, which grows
    /// once it leaves.
    fn sinks(&self) -> Option<bool> {
        for object in self.txn.state.rules.objects.values() {
            if object.present_on_battlefield() {
                let values = self.txn.characteristics(object.id).ok()?;
                if values.power.is_some_and(|power| power.is_negative()) {
                    return Some(true);
                }
            }
        }
        Some(false)
    }

    /// The most `amount` could rise by; none when nothing bounds it.
    fn rise(&self, amount: &Amount) -> Option<usize> {
        use SetExpr::Matching;
        use ZoneExpr::{Battlefield, Graveyard, Graveyards};
        let still = |stays: bool| stays.then_some(0);
        if let Some((set, stat)) = match amount {
            Amount::Total { set, stat } if *stat != Stat::ManaValue => Some((set, *stat)),
            greatest => greatest.greatest_stat(),
        } {
            let Matching {
                zone: Battlefield,
                filter,
            } = set
            else {
                return None;
            };
            let all: Vec<_> = (self.txn.state.rules.objects.values())
                .filter(|object| object.present_on_battlefield())
                .map(|object| object.id)
                .collect();
            return still(
                self.steady(filter)
                    && (self.leaving.is_empty() || stat == Stat::Power && !self.sinks()?)
                    && !chosen_cost::power_may_rise(self.txn, self.player, &all).ok()?,
            );
        }
        match amount {
            Amount::Fixed { .. }
            | Amount::CountPlayers { .. }
            | Amount::StartingLife { .. }
            | Amount::Devotion { .. } => Some(0),
            Amount::History { query } => still(match query.event {
                // CR 305.2, 601.2g: no payment plays a land.
                HistoryEvent::Cast { .. } | HistoryEvent::PlayLand {} => true,
                HistoryEvent::Activate { .. } => false,
                _ => !self.acts,
            }),
            Amount::Count {
                set:
                    Matching {
                        zone: Graveyard { .. } | Graveyards,
                        filter,
                    },
            } => self.buried(filter),
            Amount::Count { set }
            | Amount::Total { set, .. }
            | Amount::Distinct {
                set,
                characteristic: DistinctCharacteristic::Color | DistinctCharacteristic::CardType,
            } => match set {
                Matching {
                    zone: Battlefield,
                    filter,
                } => still(self.steady(filter)),
                Matching {
                    zone: Graveyard { .. } | Graveyards,
                    ..
                } => still(self.buried.is_empty() && !self.ripples),
                _ => still(!self.acts),
            },
            _ => still(!self.acts),
        }
    }

    /// Whether `amount` could neither rise nor fall.
    fn keeps(&self, amount: &Amount) -> bool {
        self.rise(amount) == Some(0)
            && (!self.acts
                || matches!(
                    amount,
                    Amount::Fixed { .. } | Amount::CountPlayers { .. } | Amount::History { .. }
                ))
    }

    /// Whether no mana ability could change the answer.
    fn settled(&self, cond: &Cond) -> bool {
        match cond {
            Cond::Among { .. }
            | Cond::CurrentPhase { .. }
            | Cond::DayNight { .. }
            | Cond::ChoseWord { .. }
            | Cond::AsCast { .. }
            | Cond::DeclaredAttackers { .. } => true,
            // CR 400.7: a source that is still there entered when it did.
            cond if *cond == Cond::source_entered() => true,
            Cond::Not { condition } => self.settled(condition),
            Cond::All { conditions } => conditions.iter().all(|c| self.settled(c)),
            Cond::Compare { left, right, .. } => self.keeps(left) && self.keeps(right),
            Cond::Exists {
                set: SetExpr::Matching { filter, .. },
            }
            | Cond::Satisfies { filter, .. } => !self.acts && self.steady(filter),
            _ => !self.acts,
        }
    }

    /// Whether a condition that fails now could hold later.
    fn begins(&self, cond: &Cond) -> bool {
        match cond {
            Cond::Exists {
                set:
                    SetExpr::Matching {
                        zone: ZoneExpr::Battlefield,
                        filter,
                    },
            } => !self.steady(filter),
            cond => !self.settled(cond),
        }
    }

    /// CR 118.8-9, 601.2b: whether a cheaper way to cast it, not open now,
    /// could be: its condition starts to hold, or what it takes is there.
    pub(super) fn opens_way(&self, definition: &Definition) -> bool {
        let arrives = |term: &CostTerm| match term {
            CostTerm::Life(_) => self.gains,
            CostTerm::Things(cost) => match cost.act {
                Act::Behold => self.returns || self.ripples || self.bestowed,
                _ if cost.takes_hand_cards() => self.returns,
                Act::Exile => self.ripples || !self.buried.is_empty(),
                _ => self.ripples || self.bestowed && !self.leaving.is_empty(),
            },
            _ => false,
        };
        definition.cast_options.iter().any(|option| {
            option.when.as_ref().is_some_and(|when| self.begins(when))
                || (option.alternative() || option.choice() || option.less.is_some())
                    && (option.price.0.iter()).any(|cost| cost.terms.iter().any(arrives))
        })
    }

    /// How much lower one change of `holder`, applied when `condition` holds,
    /// could leave the cost.
    fn change(
        &self,
        holder: Maker<'_>,
        change: &ManaChange,
        multiplier: Option<&Amount>,
        (condition, holds): (Option<&Cond>, bool),
    ) -> Option<OpenCut> {
        let now = || match multiplier {
            None => Some(Quantity::from(1)),
            Some(amount) => (Binder::holding(holder, ReadAt::Now).amount(self.txn, amount)).ok(),
        };
        let rise = || multiplier.map_or(Some(0), |amount| self.rise(amount));
        let times = match change {
            ManaChange::Reduce { .. } if holds => rise().map(|n| Quantity::from(n as i64)),
            ManaChange::Reduce { .. } if condition.is_some_and(|c| self.begins(c)) => rise()
                .and_then(|n| {
                    let mut times = now()?;
                    times.add(&Quantity::from(n as i64));
                    Some(times)
                }),
            ManaChange::Increase { .. }
                if holds
                    && (self.ripples
                        || self.leaves(holder)
                        || condition.is_some_and(|c| !self.settled(c))
                        || multiplier.is_some_and(|amount| !self.keeps(amount))) =>
            {
                now()
            }
            _ => Some(Quantity::zero()),
        };
        let mana = change.mana();
        Some(match times {
            Some(times) if times.is_zero() => OpenCut::None,
            Some(mut less) if mana.colored.is_empty() => {
                less.multiply(&mana.generic);
                OpenCut::UpTo(less)
            }
            _ if mana.colored.is_empty() => OpenCut::Generic,
            _ => OpenCut::Any,
        })
    }

    fn leaves(&self, holder: Maker<'_>) -> bool {
        holder.id().is_some_and(|id| self.leaving.contains(&id))
    }

    /// Every static rule that works, whether its condition holds now or
    /// not; none when a rule lost to another permanent could come back.
    fn statics(&self) -> Option<Vec<(Maker<'t>, &'t StaticEffect)>> {
        let statics: Vec<_> = (self.txn.held_statics(None).ok()?.iter())
            .map(|held| (held.maker, held.effect()))
            .collect();
        let hides = |(holder, effect): &(Maker<'_>, &StaticEffect)| {
            (self.ripples || self.leaves(*holder))
                && matches!(effect, StaticEffect::Continuous(Lasting { changes, .. })
                    if changes.contains(&Change::RemoveAllAbilities))
        };
        (!statics.iter().any(hides)).then_some(statics)
    }

    /// CR 601.2f: how much lower the changes to a cast of `spell`, with these
    /// values and this definition, could leave its cost.
    pub(super) fn cast_cut(
        &self,
        spell: &Object,
        values: &Characteristics,
        definition: &Definition,
    ) -> Option<OpenCut> {
        let own = (definition.static_abilities.iter())
            .filter(|ability| ability.functioning_zone == FunctioningZone::Stack)
            .map(|ability| (Maker::from(spell), &ability.effect));
        let sized = (definition.static_abilities.iter())
            .any(|ability| matches!(ability.effect, StaticEffect::DefinePowerToughness { .. }));
        let mut cut = OpenCut::None;
        let cast = Facts::spell(spell, values, definition);
        for (holder, effect) in self.statics()?.into_iter().chain(own) {
            let StaticEffect::Rule {
                rule:
                    Rule::CostChange {
                        of:
                            Priced::Spells {
                                affects,
                                caster,
                                casts,
                                cast_from,
                                paid,
                                ..
                            },
                        change:
                            CostChange {
                                by: change,
                                for_each: multiplier,
                                ..
                            },
                    },
                condition,
            } = effect
            else {
                continue;
            };
            // CR 601.2i: only completed casts count.
            if !(self.txn).static_player(caster, self.txn.seats(holder), self.player)
                || !crate::engine::spell_gifts::priced_cast(
                    self.txn,
                    self.player,
                    *casts,
                    affects,
                    *cast_from,
                    *paid,
                )
                .ok()?
            {
                continue;
            }
            if paid.is_some() && matches!(change, ManaChange::Reduce { .. }) {
                cut = both(cut, OpenCut::of(change));
                continue;
            }
            let matches = (self.txn)
                .action_scope_matches(affects, holder, &cast, None)
                .ok()?;
            // CR 604.3: the spell's own size can count what they change.
            let varies = self.ripples
                || self.acts
                    && sized
                    && matches!(affects, Scope::Matching { filter, .. } if filter.needs().stats);
            let less = if varies && matches != matches!(change, ManaChange::Reduce { .. }) {
                match change.mana().colored.is_empty() {
                    true => OpenCut::Generic,
                    false => OpenCut::Any,
                }
            } else if matches {
                let holds = self.txn.rule_holds(holder, condition.as_ref()).ok()?;
                let when = (condition.as_ref(), holds);
                self.change(holder, change, multiplier.as_ref(), when)?
            } else {
                OpenCut::None
            };
            cut = both(cut, less);
        }
        Some(cut)
    }

    /// CR 602.2b: the same for an activation. Which abilities a permanent's
    /// rule changes is left open.
    pub(super) fn activation_cut(
        &self,
        source: ObjectId,
        ability: &mtg_contracts::ActivatedAbility,
    ) -> Option<OpenCut> {
        let source = self.txn.current(source).ok()?;
        let mut cut = OpenCut::None;
        for own in &ability.cost_changes {
            let condition = own.when.as_ref();
            if condition.is_none_or(|c| self.settled(c))
                && own.for_each.as_ref().is_none_or(|n| self.keeps(n))
            {
                continue;
            }
            if own.own_mana_cost {
                return Some(OpenCut::Any);
            }
            let when = (
                condition,
                self.txn
                    .condition_holds(source.into(), condition, ReadAt::Now)
                    .ok()?,
            );
            let change = self.change(source.into(), &own.by, own.for_each.as_ref(), when)?;
            cut = both(cut, change);
        }
        for (holder, effect) in self.statics()? {
            if let StaticEffect::Rule {
                rule:
                    Rule::CostChange {
                        of:
                            Priced::Abilities {
                                abilities,
                                activator,
                                ..
                            },
                        change,
                    },
                condition,
            } = effect
                && abilities.covers(false)
                && (self.txn).static_player(activator, self.txn.seats(holder), self.player)
            {
                let holds = self.txn.rule_holds(holder, condition.as_ref()).ok()?;
                let when = (condition.as_ref(), holds);
                cut = both(
                    cut,
                    self.change(holder, &change.by, change.for_each.as_ref(), when)?,
                );
            }
        }
        Some(cut)
    }
}
