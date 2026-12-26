//! Optional deciders and resolution payments (CR 608.2d, 118.12, 702.21a).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use crate::HybridPayment;
use crate::kir::{Act, Cost, CostCardZone, CostN, CostTerm, CostX, ManaPrice, On, Pay, Things};

impl Walk<'_, '_> {
    /// CR 118.12a, 702.21a: who pays: a player, or the one controller of a
    /// spell or ability on the stack.
    fn payer(&mut self, who: &PlayerExpr) -> Result<(), KirError> {
        let PlayerExpr::ControllerOf { object } = who else {
            return self.control_player(who, true);
        };
        // It has no target list to judge the payer against.
        if self.scan {
            return self.player(who);
        }
        let on_stack = match object {
            Ref::EventStackObject => self.targeting_event(),
            Ref::Target { slot, .. } => {
                (self.target(*slot)?.stack()).is_some_and(|holds| holds.spells)
            }
            _ => false,
        };
        match on_stack {
            true => self.player(who),
            false => self.control_player(who, true),
        }
    }

    /// CR 118.12a: the payer pays with objects an activation cost could name.
    /// CR 400.2: a hand payment offers the payer's own hand, privately.
    fn chosen_payment(&self, things: &Things) -> Result<(), KirError> {
        let permanents = things.only_from(CostCardZone::Battlefield);
        if !(things.valid() || things.valid_taking_all())
            || !matches!(things.total(), None | Some((Stat::ManaValue | Stat::Power, _)))
            || matches!(things.act, Act::Behold | Act::Untap)
            // "Another" excludes the source of a permanent action only.
            || things.excludes_source() && !permanents
            || things.only_from(CostCardZone::BattlefieldOrGraveyard)
            || things.only_from(CostCardZone::AnyGraveyard)
            || things.names_one()
        {
            return unaudited("unsupported resolution object payment");
        }
        Ok(())
    }

    /// CR 107.3c, 107.3f, 608.2h: what gives a payment its X. A maximum is
    /// read again while the payer pays, so only one that cannot fall
    /// meanwhile is admitted: a number, the triggering event's amount, or the
    /// life the payer lost this turn.
    fn price_x(&mut self, x: &CostX) -> Result<(), KirError> {
        let amount = match x {
            CostX::Chosen { most: None, .. } => return Ok(()),
            CostX::Chosen {
                most: Some(most), ..
            } => {
                let lost =
                    HistoryQuery::life(HistoryWindow::Turn, HistoryPlayer::Controller, false);
                if !matches!(
                    most,
                    Amount::Fixed { .. }
                        | Amount::Var {
                            of: Ref::EventAmount
                        }
                ) && !matches!(most, Amount::History { query } if **query == lost)
                {
                    return unaudited("resolution payment X maximum");
                }
                most
            }
            CostX::Is(amount) => amount,
        };
        self.amount(amount)?;
        if self.scan {
            return Ok(());
        }
        self.counts(Read::QUANTITY, amount)
    }

    /// CR 608.2h: a number a price asks for, never below zero.
    fn price_number(&mut self, who: &PlayerExpr, amount: &Amount) -> Result<(), KirError> {
        match who {
            PlayerExpr::ControllerOf { .. } => {
                self.amount(amount)?;
                self.counts(Read::Price, amount)
            }
            _ => self.nonnegative_question_amount(amount),
        }
    }

    /// CR 118.12: one [`Node::Pay`].
    pub(super) fn pay(&mut self, pay: &Pay) -> Result<(), KirError> {
        let Pay {
            who,
            price,
            must,
            times,
            first,
        } = pay;
        // CR 101.4: each of a group is asked in turn.
        let group = matches!(
            who,
            PlayerExpr::EachPlayer | PlayerExpr::OpponentsOf { .. } | PlayerExpr::Targets { .. }
        );
        match group {
            true => self.control_player(who, false),
            false => self.payer(who),
        }?;
        if self.scan {
            for cost in &price.0 {
                let mana = cost.mana.iter().flat_map(|mana| &mana.plus);
                let terms = cost.terms.iter().filter_map(CostTerm::number);
                mana.chain(terms.filter_map(CostN::amount))
                    .chain(times.iter().filter_map(CostN::amount))
                    .try_for_each(|amount| self.amount(amount))?;
                cost.x.iter().try_for_each(|x| self.price_x(x))?;
            }
            return Ok(());
        }
        // CR 107.3, 702.24a: an X or a repeated price is one cost of one
        // player.
        let chosen = |cost: &Cost| matches!(cost.x, Some(CostX::Chosen { .. }));
        let plain = times.is_none() && !price.0.iter().any(chosen);
        if price.0.is_empty()
            || !plain && (group || price.0.len() > 1)
            || *first && !group
            || *must && (group || !plain)
        {
            return unaudited("unsupported resolution payment");
        }
        for cost in &price.0 {
            self.pay_cost(pay, cost)?;
        }
        Ok(())
    }

    /// One of the costs of `pay`.
    fn pay_cost(&mut self, pay: &Pay, cost: &Cost) -> Result<(), KirError> {
        let Pay {
            who, must, times, ..
        } = pay;
        let Cost { mana, terms, x } = cost;
        // CR 107.3: only the payment and what it buys read its X.
        let reads_x = mana.as_ref().is_some_and(|mana| mana.xs > 0)
            || terms.iter().any(|term| term.number() == Some(&CostN::X))
            || *times == Some(CostN::X);
        if let Some(x) = x {
            let plain = mana.as_ref().is_some_and(|mana| mana.hybrid.is_empty());
            let fits = match x {
                CostX::Chosen { least, .. } if pay.asks_amount() => least.is_some() || plain,
                CostX::Chosen { .. } => plain && who.is_you(),
                CostX::Is(_) => plain || mana.is_none() || who.is_you(),
            };
            if !fits {
                return unaudited("resolution payment X");
            }
            self.price_x(x)?;
        }
        if reads_x != x.is_some() {
            return unaudited("resolution payment X");
        }
        // CR 702.24a: the whole price is asked for at once.
        match times {
            None => {}
            Some(CostN::Is(times)) => self.nonnegative_question_amount(times)?,
            Some(CostN::Any | CostN::UpTo(_) | CostN::All) => {
                return unaudited("repeated resolution payment");
            }
            Some(CostN::X)
                if matches!(x, Some(CostX::Chosen { .. }))
                    && terms.is_empty()
                    && (mana.as_ref()).is_some_and(|mana| mana.xs == 0 && mana.plus.is_none()) => {}
            Some(CostN::X) => return unaudited("repeated resolution payment"),
        }
        // Every order of them is tried (CR 601.2h).
        if mana.is_none() && terms.is_empty() || terms.len() > 4 {
            return unaudited("unsupported resolution payment");
        }
        if !Things::totals_first(terms.all_things()) {
            return unaudited("weighted payment after a competing cost");
        }
        // CR 601.2h, 701.9b: drawn cards are the whole cost.
        let random = |term: &CostTerm| term.things().is_some_and(|things| things.random);
        if terms.iter().any(random) && (mana.is_some() || terms.len() > 1) {
            return unaudited("random card beside another payment");
        }
        // CR 601.2h: another payment could take a chosen permanent away.
        if terms.iter().any(CostTerm::takes_counters) && terms.len() > 1 {
            return unaudited("chosen counters beside another payment");
        }
        if let Some(mana) = mana {
            // CR 118.3c: whether the pool covers it is asked of one plain
            // price, with no half to choose and nothing beside it.
            if *must && (pay.price.0.len() > 1 || !terms.is_empty() || !mana.hybrid.is_empty()) {
                return unaudited("unsupported required resolution payment");
            }
            self.mana_payment(who, mana)?;
        }
        terms
            .iter()
            .try_for_each(|term| self.term_payment(pay, term))
    }

    fn mana_payment(&mut self, who: &PlayerExpr, mana: &ManaPrice) -> Result<(), KirError> {
        // CR 107.4e: each symbol is two distinct colors.
        let two = |symbol: &crate::ColorHybridSymbol| {
            matches!(symbol.colors[..], [HybridPayment::Mana(a), HybridPayment::Mana(b)]
                if a != b && a != crate::Color::C && b != crate::Color::C)
        };
        if mana.own || !mana.hybrid.iter().all(two) {
            return unaudited("invalid hybrid resolution payment");
        }
        if mana.base.generic.is_negative() || !mana.base.colored.is_empty() && mana.plus.is_some() {
            return unaudited("invalid fixed mana payment");
        }
        match &mana.plus {
            Some(plus) => self.price_number(who, plus),
            None => Ok(()),
        }
    }

    fn term_payment(&mut self, pay: &Pay, term: &CostTerm) -> Result<(), KirError> {
        let Pay { who, must, .. } = pay;
        match term {
            CostTerm::Life(CostN::X) => Ok(()),
            CostTerm::Life(CostN::Is(amount)) => self.price_number(who, amount),
            CostTerm::Player { kind, n } => {
                let some = *n == CostN::X || n.fixed().is_some_and(Quantity::is_positive);
                match *kind == crate::kir::PlayerCounterKind::Energy && some {
                    true => Ok(()),
                    false => unaudited("unsupported resolution payment"),
                }
            }
            CostTerm::Top { n, .. } if !must && n.fixed().is_some_and(Quantity::is_positive) => {
                Ok(())
            }
            CostTerm::The {
                act,
                what: Ref::Source,
            } => {
                // CR 400.7, 603.10a: a self-death trigger functions on the
                // battlefield but its "it" would name the graveyard successor.
                if self.env.source_zone != FunctioningZone::Battlefield
                    || !matches!(self.env.context, Context::Triggered | Context::Activated)
                    || self.env.event.is_some_and(|event| {
                        event.alternatives().any(|e| {
                            e.looks_back() && e.object().is_some_and(|p| p.is_ref(Ref::Source))
                        })
                    })
                {
                    return unaudited("payment:source_not_on_battlefield");
                }
                match who.is_you() && matches!(act, Act::Sacrifice | Act::Exile) {
                    true => Ok(()),
                    false => unaudited("unsupported source payment"),
                }
            }
            CostTerm::Counters {
                put: false,
                on: On::The(Ref::Source),
                kind: CounterPick::Named(_),
                n,
            } if !must && who.is_you() && n.fixed().is_some_and(Quantity::is_positive) => {
                match self.env.source_zone {
                    FunctioningZone::Battlefield => Ok(()),
                    _ => unaudited("payment:source_not_on_battlefield"),
                }
            }
            // CR 118.12a: "unless you remove a counter from a permanent you control".
            CostTerm::Counters {
                put: false,
                on: On::One(filter) | On::Among(filter),
                kind: CounterPick::Named(_) | CounterPick::Any,
                n,
            } if !must
                && n.fixed().is_some_and(Quantity::is_positive)
                && (Acting::Payment { battlefield: true }).reads(filter) =>
            {
                Ok(())
            }
            CostTerm::Things(things) if *must && things.act != Act::Sacrifice => {
                unaudited("unsupported required resolution payment")
            }
            CostTerm::Things(things) => self.chosen_payment(things),
            _ => unaudited("unsupported resolution payment"),
        }
    }

    /// CR 603.12, 118.12: what the text of "When you do" after `pay` reads of
    /// it: the permanent sacrificed (CR 608.2h).
    pub(super) fn paid_event(&self, pay: &Pay) -> Result<Option<EventPattern>, KirError> {
        if pay.must || !pay.who.is_you() {
            return unaudited("reflexive trigger payer");
        }
        // CR 118.3a: a payment of nothing is no event. A chosen X may be
        // zero (CR 118.5).
        let nothing = |cost: &Cost| {
            cost.x.is_none()
                && (cost.mana.iter()).all(|mana| {
                    mana.hybrid.is_empty()
                        && (mana.plus.is_some() || mana.base == crate::ManaCost::default())
                })
                && (cost.terms.iter()).all(|term| {
                    matches!(term, CostTerm::Life(n) if n.fixed().is_none_or(|n| !n.is_positive()))
                })
        };
        if pay.price.0.iter().any(nothing) {
            return unaudited("reflexive trigger payment");
        }
        Ok(match pay.price.sole_term() {
            Some(CostTerm::Things(things))
                if things.act == Act::Sacrifice
                    && let [part] = things.any_of.as_slice() =>
            {
                Some(
                    (EventAct::Sacrifices.of(part.filter.clone()))
                        .who(pay.who.clone())
                        .into(),
                )
            }
            // CR 603.12: only a sacrifice's object has a reader.
            Some(CostTerm::The { .. }) => {
                return unaudited("reflexive trigger object payment");
            }
            _ => None,
        })
    }
}
