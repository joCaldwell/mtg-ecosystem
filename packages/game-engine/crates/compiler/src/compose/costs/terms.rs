//! The one reader of printed costs (CR 118.1, 601.2b, 602.1a, 608.2d). Where a
//! cost is paid says which of its terms can be; a new kind of cost goes here.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use crate::operands::Place;
use ast::ObjectFilterCounterConstraintsItemCounter as Counter;
use kir::{Act, CounterPick, On, Ref};

/// Reads costs in their place, `at`.
pub(crate) struct Reader<'a, P> {
    pub(crate) at: &'a mut P,
    /// CR 107.3f, 608.2h: what gives a payment its {X}, or the number its
    /// payer picks or its text measures, which later words read.
    pub(crate) x: Option<kir::CostX>,
    /// CR 601.2b, 602.2b: its payer announces its X before they pay.
    pub(crate) announced: bool,
}

/// CR 602.2b, 605.3a: a printed cost, with what paying it announces
/// (CR 107.3a, 107.4e-f), and the zone its source is in as it is paid
/// (CR 113.6j, 700.7): where the cost takes the source itself from.
pub(crate) fn announced(costs: &[ast::Cost]) -> Result<(Cost, FunctioningZone), Failure> {
    let mut at = Printed::cost();
    let mut reader = Reader {
        at: &mut at,
        x: None,
        announced: true,
    };
    let mut zone = FunctioningZone::Battlefield;
    for cost in costs {
        match cost {
            ast::Cost::Discard(_) if reader.own(cost)?.is_some() => zone = FunctioningZone::Hand,
            ast::Cost::Exile(exile) if exile.from.is_some() && reader.own(cost)?.is_some() => {
                zone = FunctioningZone::Graveyard;
            }
            ast::Cost::Reveal(_) if reader.own(cost)?.is_some() => zone = FunctioningZone::Hand,
            _ => {}
        }
    }
    let (mana, terms) = reader.whole(costs, None)?;
    Ok((Cost::of(mana, terms.apart_from_source(zone)), zone))
}

impl<P: Place> Reader<'_, P> {
    /// Its mana and its other terms, all of it `for_each` of something.
    pub(crate) fn whole(
        &mut self,
        costs: &[ast::Cost],
        for_each: Option<&ast::Amount>,
    ) -> Result<(Option<kir::ManaPrice>, kir::Terms), Failure> {
        if costs.is_empty() {
            return Err(unsupported("compose.cost", "missing cost"));
        }
        let mut mana = None;
        let mut terms = kir::Terms::default();
        for cost in costs {
            if for_each.is_some() && !matches!((cost, costs), (ast::Cost::Mana(_), [_])) {
                return Err(multiplied());
            }
            match self.mana(cost, for_each)? {
                None => terms.push(self.term(cost)?),
                Some(more) => {
                    mana = Some(match mana.take() {
                        None => more,
                        Some(base) => beside(base, more)?,
                    });
                }
            }
        }
        Ok((mana, terms))
    }

    fn mana(
        &mut self,
        cost: &ast::Cost,
        for_each: Option<&ast::Amount>,
    ) -> Result<Option<kir::ManaPrice>, Failure> {
        Ok(Some(match cost {
            ast::Cost::Mana(mana) => {
                // A parser symbol is a complete symbol. Reject embedded
                // braces instead of reinterpreting them as other terms.
                let printed = activation_mana(&mana.symbols, "compose.cost")?;
                if printed.xs > 0 && !self.announced && self.x.is_none() {
                    return Err(unread_x());
                }
                match for_each.or(mana.multiplier.as_deref()) {
                    Some(_) if self.announced => return Err(multiplied()),
                    Some(each) => counted(self.at, printed, each)?,
                    None => printed,
                }
            }
            // CR 701.67a: "waterbend [cost]" pays that mana.
            ast::Cost::Waterbend(bend) if self.announced => kir::ManaPrice {
                by_tapping: true,
                ..activation_mana(&bend.symbols, "compose.cost")?
            },
            // "Any amount of mana", or as much generic mana as the text counts.
            ast::Cost::ManaAmount(mana) if mana.unit.is_none() && !self.announced => {
                match self.number(&mana.amount)? {
                    CostN::X => kir::ManaPrice {
                        xs: 1,
                        ..kir::ManaPrice::default()
                    },
                    CostN::Is(amount) => kir::ManaPrice {
                        plus: Some(amount),
                        ..kir::ManaPrice::default()
                    },
                    _ => return Err(unread(cost)),
                }
            }
            _ => return Ok(None),
        }))
    }

    /// One cost that isn't mana.
    pub(crate) fn term(&mut self, cost: &ast::Cost) -> Result<CostTerm, Failure> {
        if let Some((act, what)) = self.own(cost)? {
            return Ok(CostTerm::The { act, what });
        }
        if let Some(top) = exile_top(cost) {
            return top;
        }
        if let Some(act) = self.host(cost) {
            return Ok(CostTerm::Things(kir::Things::named(Ref::AttachedTo, act)));
        }
        Ok(match cost {
            ast::Cost::TapSelf(_) => CostTerm::Tap,
            ast::Cost::UntapSelf(_) => source(Act::Untap),
            // CR 107.14: energy always charges the payer, never the source.
            ast::Cost::Energy(pay) => CostTerm::Player {
                kind: kir::PlayerCounterKind::Energy,
                n: self.number(&pay.amount)?,
            },
            ast::Cost::PayLife(pay) if pay.multiplier.is_some() => return Err(multiplied()),
            ast::Cost::PayLife(pay) => CostTerm::Life(self.number(&pay.amount)?),
            // CR 701.17a: "Mill N cards" from the payer's own library.
            ast::Cost::Mill(mill) => CostTerm::Top {
                exile: false,
                n: CostN::of(fixed_positive_amount(&mill.amount)?),
            },
            ast::Cost::RemoveCounters(remove) => self.removed(cost, remove)?,
            ast::Cost::PutCounters(put) => CostTerm::Counters {
                put: true,
                on: match self.the(&put.on)? {
                    Some(own) => On::The(own),
                    None => On::One(holder_paying(cost, &put.on)?),
                },
                kind: CounterPick::Named(crate::operands::object_counter_kind(
                    &put.counter.r#type,
                )?),
                n: CostN::of(fixed_positive_amount(&put.count)?),
            },
            // CR 701.68a: N -1/-1 counters on a creature you control.
            ast::Cost::Blight(blight) => CostTerm::Counters {
                put: true,
                on: On::One(Pred::creatures()),
                kind: CounterPick::Named(kir::CounterKind::MinusOneMinusOne),
                n: CostN::of(fixed_positive_amount(&blight.amount)?),
            },
            ast::Cost::RevealChosenPlayer(_) => CostTerm::RevealChoice {
                link: crate::operands::kept_player_link().ok_or_else(|| unread(cost))?,
            },
            ast::Cost::Sacrifice(_)
            | ast::Cost::Discard(_)
            | ast::Cost::TapObjects(_)
            | ast::Cost::UntapObjects(_)
            | ast::Cost::CollectEvidence(_)
            | ast::Cost::Behold(_)
            | ast::Cost::Reveal(_)
            | ast::Cost::Exile(_)
            | ast::Cost::Return(_) => CostTerm::Things(chosen::lower(cost)?),
            other => return Err(unread(other)),
        })
    }

    /// CR 400.7: what `cost` does with one object that nobody chooses.
    fn own(&mut self, cost: &ast::Cost) -> Result<Option<(Act, Ref)>, Failure> {
        let (act, what) = match cost {
            ast::Cost::Sacrifice(cost) => (Act::Sacrifice, &*cost.what),
            ast::Cost::TapObjects(cost) => (Act::Tap, &*cost.what),
            // CR 701.20a: a hand card reveals itself.
            ast::Cost::Reveal(cost) if (cost.from.as_deref()).is_some_and(your_hand) => {
                (Act::Reveal, &*cost.what)
            }
            ast::Cost::Exert(cost) => (Act::Exert, &*cost.what),
            ast::Cost::Unattach(cost) => (Act::Unattach, &*cost.what),
            ast::Cost::Return(cost)
                if cost.from.is_none() && matches!(cost.owner, ast::CostReturnOwner::Owner) =>
            {
                (Act::Return, &*cost.what)
            }
            ast::Cost::Exile(cost)
                if (cost.from.as_deref())
                    .is_none_or(|from| self.announced && your_graveyard(from)) =>
            {
                (Act::Exile, &*cost.what)
            }
            ast::Cost::Discard(cost) if cost.random.is_none() => match &*cost.what {
                ast::CostDiscardWhat::ObjectRef(what) => (Act::Discard, &**what),
                _ => return Ok(None),
            },
            _ => return Ok(None),
        };
        Ok(self.the(what)?.map(|what| (act, what)))
    }

    /// CR 303.4, 301.5: "sacrifice enchanted creature" takes what the source is
    /// attached to, as chosen things are taken: it is a described thing, and
    /// the payment records what it was.
    fn host(&self, cost: &ast::Cost) -> Option<Act> {
        let (act, what) = match cost {
            ast::Cost::Sacrifice(cost) => (Act::Sacrifice, &cost.what),
            ast::Cost::TapObjects(cost) => (Act::Tap, &cost.what),
            _ => return None,
        };
        (self.announced && crate::references::names_attached_host(what)).then_some(act)
    }

    /// The object `what` names without a choice.
    fn the(&mut self, what: &ast::ObjectRef) -> Result<Option<Ref>, Failure> {
        use ast::ObjectRef as O;
        // CR 201.5a: a quoted ability's name for the object that grants it.
        if crate::references::grantor(what) {
            return Ok(Some(Ref::Grantor));
        }
        if self.announced && crate::references::names_source(what) {
            return Ok(Some(Ref::Source));
        }
        if !matches!(what, O::It(_) | O::That(_) | O::This(_) | O::SelfObject(_)) {
            return Ok(None);
        }
        match self.at.object(what)? {
            Ref::Source => Ok(Some(Ref::Source)),
            _ => Err(unsupported("compose.cost", "payment:object")),
        }
    }

    /// CR 107.1b-c, 107.3, 608.2h: how much of one thing is paid. While an
    /// effect resolves, a number the payer picks, or one the text measures,
    /// is the X of the payment, which later words read as "that much".
    fn number(&mut self, amount: &ast::Amount) -> Result<CostN, Failure> {
        let defines = match amount {
            ast::Amount::X(_) if self.announced || self.x.is_some() => return Ok(CostN::X),
            ast::Amount::X(_) => return Err(unread_x()),
            ast::Amount::Fixed(_) => return Ok(CostN::of(fixed_positive_amount(amount)?)),
            ast::Amount::Chosen(_) if self.announced => {
                return Err(unsupported("compose.cost", "cost:chosen_amount"));
            }
            ast::Amount::Chosen(any) => {
                let most = any.maximum.as_deref();
                kir::CostX::Chosen {
                    least: u32::try_from(any.minimum).ok(),
                    most: (most.map(|most| crate::operands::lower_number(self.at, most)))
                        .transpose()?,
                }
            }
            measured => {
                let read = crate::operands::lower_number(self.at, measured)?;
                // CR 107.1a: "half your life, rounded up".
                if self.announced || matches!(measured, ast::Amount::Half(_)) {
                    return Ok(CostN::Is(read));
                }
                kir::CostX::Is(read)
            }
        };
        match self.x.replace(defines) {
            None => Ok(CostN::X),
            Some(_) => Err(duplicate()),
        }
    }

    /// CR 118.3, 601.2h: counters of one kind removed from the source, or
    /// counters from what is chosen as the cost is paid, of any kind too. A number its payer says is announced (CR 107.1c, 601.2b).
    fn removed(
        &mut self,
        cost: &ast::Cost,
        remove: &ast::CostRemoveCounters,
    ) -> Result<CostTerm, Failure> {
        let gap = |what: &str| unsupported("cost", format!("counter removal: {what}"));
        let n = match &*remove.count {
            ast::CostRemoveCountersCount::All => CostN::All,
            ast::CostRemoveCountersCount::Amount(count) => match &**count {
                ast::Amount::X(_) => CostN::X,
                ast::Amount::Chosen(any) => match (any.minimum, &any.maximum) {
                    // "Any number of", none too, or "one or more".
                    (0, None) => CostN::X,
                    (1, None) => CostN::Any,
                    _ => return Err(gap("chosen count")),
                },
                count => CostN::of(fixed_positive_amount(count)?),
            },
        };
        let kind = match &*remove.counter {
            Counter::CounterSpec(spec) => {
                CounterPick::Named(crate::operands::object_counter_kind(&spec.r#type)?)
            }
            Counter::Any => CounterPick::Any,
        };
        let on = match (&kind, self.the(&remove.from)?) {
            _ if remove.distributed.is_some() => On::Among(holders_paying(cost, &remove.from)?),
            (CounterPick::Named(_), Some(own)) => On::The(own),
            // The payer picks the kind as they pick the permanent.
            (_, Some(own)) => On::One(Pred(vec![Atom::Is { object: own }])),
            (_, None) => On::One(holder_paying(cost, &remove.from)?),
        };
        let counted = match on {
            On::The(_) => true,
            On::One(_) => n.fixed().is_some(),
            On::Among(_) => n.fixed().is_some() || n == CostN::X,
        };
        if !counted {
            return Err(gap("chosen permanent"));
        }
        Ok(CostTerm::Counters {
            put: false,
            on,
            kind,
            n,
        })
    }
}

fn unread_x() -> Failure {
    unsupported("compose.cost", "payment:x_unread")
}

/// "Exile the top N cards of your library".
pub(crate) fn exile_top(cost: &ast::Cost) -> Option<Result<CostTerm, Failure>> {
    let ast::Cost::Exile(exile) = cost else {
        return None;
    };
    let ast::ObjectRef::LibraryCards(cards) = &*exile.what else {
        return None;
    };
    let top = cards.position == ast::ZoneRefPosition::Top;
    (top && exile.from.is_none() && your_zone(&cards.of, ast::Zone::Library)).then(|| {
        Ok(CostTerm::Top {
            exile: true,
            n: CostN::of(fixed_positive_amount(&cards.count)?),
        })
    })
}

/// CR 601.2h: one matching permanent controlled by the payer.
fn holder_paying(cost: &ast::Cost, subject: &ast::ObjectRef) -> Result<Pred, Failure> {
    match chosen_objects(subject) {
        Some((filter, 1)) => payers(cost, filter),
        _ => Err(unread(cost)),
    }
}

/// CR 118.3: "from among [permanents] you control".
fn holders_paying(cost: &ast::Cost, subject: &ast::ObjectRef) -> Result<Pred, Failure> {
    match subject {
        ast::ObjectRef::Each(each) => payers(cost, &each.filter),
        _ => Err(unread(cost)),
    }
}

/// What `filter` says of the payer's own permanents.
fn payers(cost: &ast::Cost, filter: &ast::ObjectFilter) -> Result<Pred, Failure> {
    if filter.control != Some(ast::ObjectFilterControl::You) {
        return Err(unread(cost));
    }
    let mut chosen = Printed::cost().describe(filter, Thing::Permanent)?;
    // CR 118.3: a cost is paid with the payer's own.
    (chosen.0).retain(|atom| !matches!(atom, Atom::ControlledBy { .. }));
    Ok(chosen)
}

/// CR 107.4b, 608.2h: "{N} for each": as much generic mana, counted.
fn counted(
    at: &mut impl Place,
    mana: kir::ManaPrice,
    each: &ast::Amount,
) -> Result<kir::ManaPrice, Failure> {
    let factor = mana.base.generic.clone();
    if mana != kir::ManaPrice::from(generic(factor.clone())) {
        return Err(unsupported("compose.cost", "payment:mana_symbol"));
    }
    let count = crate::operands::lower_number(at, each)?;
    let plus = match factor == Quantity::from(1) {
        true => count,
        false => kir::Amount::Times {
            factor,
            of: Box::new(count),
        },
    };
    Ok(kir::ManaPrice {
        plus: Some(plus),
        ..kir::ManaPrice::default()
    })
}

/// "{1} plus an additional {1} for each".
fn beside(base: kir::ManaPrice, more: kir::ManaPrice) -> Result<kir::ManaPrice, Failure> {
    let fixed = kir::ManaPrice::from(generic(base.base.generic.clone()));
    if base != fixed || more.plus.is_none() {
        return Err(duplicate());
    }
    Ok(kir::ManaPrice {
        base: base.base,
        ..more
    })
}

fn generic(generic: Quantity) -> ManaCost {
    ManaCost {
        generic,
        ..ManaCost::default()
    }
}
