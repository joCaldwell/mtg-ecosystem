//! Remaining open choices, one-click recommendations, and `ManaUses`.
use super::{ManaUses, PickedMana, PlannedMana, Production, Staging, UsableMana};
use crate::pay_split::Lot;
use crate::{CostPart, ManaEffect, ManaOption};
use mtg_contracts::{Color, ManaCost, Quantity, mana_announcements};

impl<'a> Staging<'a> {
    /// The candidate of each source, and its every activation the staged steps
    /// leave.
    fn choices(&self) -> impl Iterator<Item = (u32, Vec<(PlannedMana, Production<'a>)>)> {
        (self.offers.iter())
            .map(|(object, offer)| {
                let staged = self.staged.iter().filter(|step| step.source == **object);
                let mut choices = vec![];
                for (option, ability) in (0u32..).zip(&offer.options) {
                    // CR 605.3a: an ability works again while its source stays,
                    // untapped if it taps, and its limit lasts.
                    let used = staged.clone().filter(|step| step.option == option).count();
                    let over = ability.left.is_some_and(|left| used >= left as usize);
                    if used > 0 && over
                        || staged.clone().any(|step| self.spends(step, ability))
                        || !self.taken.leaves(object, ability)
                        || !self.takes_left(object, ability)
                    {
                        continue;
                    }
                    let outputs = (0u32..)
                        .zip(&ability.outputs)
                        .map(|(output, mana)| (Some(output), mana.as_slice()));
                    let unlisted = ability.outputs.is_empty().then_some((None, &[][..]));
                    let announced = mana_announcements(ability.cost.as_ref(), &ability.hybrid);
                    for (output, mana) in outputs.chain(unlisted) {
                        let (made, asked) = self.made(offer, option, output, mana);
                        choices.extend(announced.iter().cloned().map(|(cost, hybrid)| {
                            let step = PlannedMana {
                                source: (*object).clone(),
                                option,
                                output,
                                hybrid,
                                pays: None,
                                takes: vec![],
                            };
                            let production = Production {
                                option: ability,
                                mana,
                                made,
                                asked,
                                cost,
                            };
                            (step, production)
                        }));
                    }
                }
                (offer.candidate, choices)
            })
            .filter(|(_, choices)| !choices.is_empty())
    }

    /// Whether `step` uses up what `ability` of the same source needs.
    fn spends(&self, step: &PlannedMana, ability: &ManaOption) -> bool {
        self.production(step).is_none_or(|made| {
            made.option.taps && ability.taps
                || (made.option.effects.iter())
                    .any(|effect| effect.takes_source() || *effect == ManaEffect::Other)
        })
    }

    /// Still-needed symbols first, then no side effect, then no cost or
    /// restriction. Restricted mana this purchase can't spend is never needed,
    /// and a nested cost is funded only from unrestricted mana.
    pub(super) fn recommended(
        &self,
        funding: Option<&ManaCost>,
        left: &ManaCost,
    ) -> Vec<PlannedMana> {
        let due = funding.unwrap_or(left);
        let tests = due.parts.iter().map(|part| CostPart::Only(part.by));
        let need = due.colored.iter().map(|color| CostPart::Color(*color));
        let need: Vec<_> = need.chain(tests).collect();
        let spendable =
            |p: &Production<'_>| p.spendable() && (funding.is_none() || !p.option.restricted);
        let useful = |p: &Production<'_>| need.iter().any(|slot| p.pays(*slot));
        (self.choices())
            .filter_map(|(_, choices)| match best(&choices, spendable, useful)[..] {
                [at] if !choices[at].1.harmful() => Some(choices[at].0.clone()),
                _ => None,
            })
            .collect()
    }

    /// CR 107.4b: which of the tied activations of the source `candidate`
    /// pays `part`, that any mana pays, when none can matter more than
    /// another: the first whose colors aren't owed, else the first.
    fn either(
        &self,
        candidate: u32,
        choices: &[(PlannedMana, Production<'_>)],
        tied: &[usize],
        part: CostPart,
    ) -> Option<usize> {
        let made = |at: &usize| choices[*at].1.made;
        let plain = |p: &Production<'_>| p.cost.is_none() && !p.option.restricted;
        let first = tied.first()?;
        let amount = Quantity::from(i64::try_from(made(first).len()).ok()?);
        // A symbol takes one mana, and none may be left over.
        let room = match part {
            CostPart::Generic => {
                (self.picks.cost.generic.clone()).min(self.picks.owed.generic.clone())
            }
            CostPart::Color(_) | CostPart::Only(_) => 1.into(),
        };
        if self.slot(part) != CostPart::Generic
            || !self.made.alike.contains(&candidate)
            || amount > room
            || !(tied.iter()).all(|at| {
                plain(&choices[*at].1)
                    && made(at).len() == made(first).len()
                    && choices[*at].1.costs() == choices[*first].1.costs()
            })
        {
            return None;
        }
        let owed = &self.picks.cost.colored;
        let spare = |at: &&usize| !made(at).iter().any(|color| owed.contains(color));
        Some(*tied.iter().find(spare).unwrap_or(first))
    }

    /// What each activation still open, and each kind of reserve and spare
    /// mana among `lots`, can still be picked for.
    pub(super) fn uses(&self, funding: Option<&ManaCost>, lots: &[Lot]) -> Vec<ManaUses> {
        let mut parts = vec![];
        for part in (self.picks.owed.colored.iter())
            .map(|color| CostPart::Color(*color))
            .chain((self.picks.owed.parts.iter()).map(|part| CostPart::Only(part.by)))
            .chain((!self.picks.owed.generic.is_zero()).then_some(CostPart::Generic))
        {
            if !parts.contains(&part) {
                parts.push(part);
            }
        }
        let funds = |color: &Color| {
            funding.is_some_and(|due| !due.generic.is_zero() || due.colored.contains(color))
        };
        let mut uses = vec![];
        for (candidate, choices) in self.choices() {
            let mut click = vec![vec![]; choices.len()];
            for part in &parts {
                let useful = |p: &Production<'_>| p.pays(self.slot(*part));
                let tied = best(&choices, |p| p.spendable(), useful);
                let at = match tied[..] {
                    [at] => Some(at),
                    _ => self.either(candidate, &choices, &tied, *part),
                };
                if let Some(at) = at
                    && useful(&choices[at].1)
                {
                    click[at].push(*part);
                }
            }
            for ((step, made), click) in choices.into_iter().zip(click) {
                let any = |test: &dyn Fn(&Color) -> bool| made.made.iter().any(test);
                uses.push(ManaUses {
                    pays: (parts.iter().copied())
                        .filter(|part| made.spendable() && made.pays(self.slot(*part)))
                        .collect(),
                    funds: !made.option.restricted && any(&funds),
                    click,
                    mana: UsableMana::Step {
                        source: step.source,
                        option: step.option,
                        output: step.output,
                        hybrid: step.hybrid,
                    },
                });
            }
        }
        let spare = lots.iter().filter(|lot| lot.spare);
        for lot in self.picks.reserve.iter().chain(spare) {
            if lot.pick.is_some() || lot.amount.is_zero() {
                continue;
            }
            let Some(mana) = lot.picked_as() else {
                continue;
            };
            let mana = match mana {
                PickedMana::Pool { group } => UsableMana::Pool { group },
                PickedMana::Spare { source, color } => UsableMana::Spare { source, color },
            };
            let pays: Vec<_> = (parts.iter().copied())
                .filter(|part| lot.spendable && self.slot(*part).admits(lot.color, lot.from))
                .collect();
            uses.push(ManaUses {
                mana,
                funds: !lot.ruled && funds(&lot.color),
                click: pays.clone(),
                pays,
            });
        }
        uses
    }
}

/// The best of a source's choices, when they are spendable, and harmful only
/// where every choice does the same: useful first, then without side effects, then without a cost or
/// restriction. One click needs just one, or a tie that nothing breaks.
fn best(
    choices: &[(PlannedMana, Production<'_>)],
    spendable: impl Fn(&Production<'_>) -> bool,
    useful: impl Fn(&Production<'_>) -> bool,
) -> Vec<usize> {
    let rank = |p: &Production<'_>| {
        let useful = spendable(p) && useful(p);
        let plain = p.cost.is_none() && !p.option.restricted;
        (!useful, p.harmful(), !plain)
    };
    let least = choices.iter().map(|(_, p)| rank(p)).min();
    let tied = (choices.iter().enumerate()).filter(|(_, (_, p))| Some(rank(p)) == least);
    let same_cost =
        |p: &Production<'_>| choices.iter().all(|(_, other)| p.costs() == other.costs());
    let fits =
        |p: &Production<'_>| spendable(p) && !p.made.is_empty() && (!p.harmful() || same_cost(p));
    let tied: Vec<_> = tied.map(|(at, (_, p))| (at, fits(p))).collect();
    if tied.iter().all(|(_, fits)| *fits) {
        tied.into_iter().map(|(at, _)| at).collect()
    } else {
        vec![]
    }
}
