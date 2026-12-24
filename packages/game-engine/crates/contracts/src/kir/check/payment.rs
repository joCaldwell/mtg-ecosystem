//! Optional deciders and resolution payments (CR 608.2d, 118.12, 702.21a).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use crate::kir::{Act, Cost, CostN, CostTerm, CostX, ManaPrice, Part, Pay, What};
use crate::{CostCardZone, HybridPayment};

impl Walk<'_, '_> {
    /// CR 608.2d, 118.12: the one named player who decides an optional
    /// action or a payment, checked by [`Self::control_player`] or
    /// [`Self::payer`].
    /// CR 608.2b: a target player decides only as the program's one
    /// required target, so an illegal one leaves nothing to resolve; core
    /// records a departed decider as unable (CR 800.4a).
    pub(super) fn decider(&self, player: &PlayerExpr) -> Result<(), KirError> {
        match player {
            PlayerExpr::Is {
                who: Ref::Target { .. },
            } if !matches!(self.env.targets, [only] if only.number.is_one()) => {
                unaudited("target decider beside other targets")
            }
            PlayerExpr::Is { .. } => Ok(()),
            _ => unaudited("optional choice on behalf of another player"),
        }
    }

    /// CR 118.12a, 702.21a: who pays: a player, or the one controller of a
    /// spell or ability on the stack.
    fn payer(&mut self, who: &PlayerExpr) -> Result<(), KirError> {
        let PlayerExpr::ControllerOf { object } = who else {
            return self.control_player(who, true);
        };
        let on_stack = match object {
            Ref::EventStackObject => self.targeting_event(),
            Ref::Target { slot, .. } => {
                (self.target(*slot)?.stack()).is_some_and(|holds| holds.spells)
            }
            _ => false,
        };
        match self.scan || on_stack {
            true => self.player(who),
            false => self.control_player(who, true),
        }
    }

    /// CR 118.12a: the payer pays with one object the activation cost names.
    /// CR 400.2: a hand payment offers the payer's own hand, privately.
    fn chosen_payment(&self, who: &PlayerExpr, act: Act, what: &What) -> Result<(), KirError> {
        let refused = || unaudited("unsupported resolution object payment");
        let What::Chosen {
            n,
            random: false,
            any_of,
        } = what
        else {
            return refused();
        };
        let [
            Part {
                filter,
                zone,
                another,
            },
        ] = any_of.as_slice()
        else {
            return refused();
        };
        // "Another" excludes the source of a permanent action only.
        let permanents = *zone == CostCardZone::Battlefield;
        if n.fixed() != Some(&Quantity::from(1))
            || !cost_characteristic_predicate(filter, permanents)
            || *another && !permanents
            || act == Act::Exile
                && matches!(
                    zone,
                    CostCardZone::Battlefield | CostCardZone::BattlefieldOrGraveyard
                )
        {
            return refused();
        }
        match who {
            PlayerExpr::ControllerOf { .. } => Ok(()),
            who => self.decider(who),
        }
    }

    /// CR 107.3c, 107.3f, 608.2h: what gives a payment its X. A maximum is
    /// read again while the payer pays, so only one that cannot fall
    /// meanwhile is admitted: a number, the triggering event's amount, or the
    /// life the payer lost this turn.
    fn price_x(&mut self, x: &CostX) -> Result<(), KirError> {
        let amount = match x {
            CostX::Chosen { most: None } => return Ok(()),
            CostX::Chosen { most: Some(most) } => {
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
        self.audit_quantity(amount)
    }

    /// CR 608.2h: a number a price asks for, never below zero.
    fn price_number(&mut self, who: &PlayerExpr, amount: &Amount) -> Result<(), KirError> {
        match who {
            PlayerExpr::ControllerOf { .. } => {
                self.amount(amount)?;
                self.audit_board_price(amount)
            }
            _ => self.nonnegative_control_amount(amount),
        }
    }

    /// CR 118.12: one [`Node::Pay`].
    pub(super) fn pay(&mut self, pay: &Pay) -> Result<(), KirError> {
        let Pay {
            who,
            price,
            must,
            times,
        } = pay;
        self.payer(who)?;
        // A scan has no target list or event to judge the payer against.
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
        let Some(Cost { mana, terms, x }) = price.sole() else {
            return unaudited("a price of several costs");
        };
        // CR 107.3: only the payment and what it buys read its X.
        let reads_x = mana.as_ref().is_some_and(|mana| mana.xs > 0)
            || terms.iter().any(|term| term.number() == Some(&CostN::X))
            || *times == Some(CostN::X);
        if let Some(x) = x {
            let plain = mana.as_ref().is_some_and(|mana| mana.hybrid.is_empty());
            let fits = match x {
                CostX::Chosen { .. } => plain && (who.is_you() || pay.any_amount()),
                CostX::Is(_) => plain || who.is_you(),
            };
            if !fits || *must {
                return unaudited("resolution payment X");
            }
            self.price_x(x)?;
        }
        if reads_x != x.is_some() {
            return unaudited("resolution payment X");
        }
        // CR 702.24a: the whole price is asked for at once, so each kind of
        // cost says how it is multiplied.
        match times {
            None => {}
            Some(CostN::Is(times)) => {
                self.nonnegative_control_amount(times)?;
                if !(mana.is_some() || matches!(terms.as_slice(), [CostTerm::Life(_)])) {
                    return unaudited("repeated resolution payment");
                }
            }
            Some(CostN::X) => {
                if !matches!(x, Some(CostX::Chosen { .. }))
                    || !(mana.as_ref()).is_some_and(|mana| mana.xs == 0 && mana.plus.is_none())
                {
                    return unaudited("repeated resolution payment");
                }
            }
        }
        match (mana, terms.as_slice()) {
            (Some(mana), []) => self.mana_payment(who, mana),
            (None, [term]) => self.term_payment(who, *must, term),
            _ => unaudited("unsupported resolution payment"),
        }?;
        if *must
            && !matches!(terms.as_slice(), [CostTerm::Things { act, what }]
            if *act == Act::Sacrifice || matches!(what, What::The(_)))
        {
            return unaudited("unsupported required resolution payment");
        }
        Ok(())
    }

    fn mana_payment(&mut self, who: &PlayerExpr, mana: &ManaPrice) -> Result<(), KirError> {
        let printed = mana.base.generic.is_positive() || !mana.base.colored.is_empty();
        match mana.hybrid.as_slice() {
            [] => {}
            // CR 107.4e: two distinct colors.
            [symbol]
                if !printed
                    && mana.base.parts.is_empty()
                    && mana.plus.is_none()
                    && who.is_you()
                    && matches!(symbol.colors[..], [HybridPayment::Mana(a), HybridPayment::Mana(b)]
                        if a != b && a != crate::Color::C && b != crate::Color::C) => {}
            _ => return unaudited("invalid hybrid resolution payment"),
        }
        if mana.base.generic.is_negative() || !mana.base.colored.is_empty() && mana.plus.is_some() {
            return unaudited("invalid fixed mana payment");
        }
        match &mana.plus {
            Some(plus) => self.price_number(who, plus),
            None => Ok(()),
        }
    }

    fn term_payment(
        &mut self,
        who: &PlayerExpr,
        must: bool,
        term: &CostTerm,
    ) -> Result<(), KirError> {
        match term {
            CostTerm::Life(CostN::X) => Ok(()),
            CostTerm::Life(CostN::Is(amount)) => self.price_number(who, amount),
            CostTerm::Player { kind, n } => {
                let some = n.fixed().is_some_and(Quantity::is_positive);
                match *kind == crate::kir::PlayerCounterKind::Energy && some && who.is_you() {
                    true => Ok(()),
                    false => unaudited("unsupported resolution payment"),
                }
            }
            CostTerm::Things {
                act,
                what: What::The(Ref::Source),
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
                match must && who.is_you() && matches!(act, Act::Sacrifice | Act::Exile) {
                    true => Ok(()),
                    false => unaudited("unsupported source payment"),
                }
            }
            CostTerm::Things { act, what } => self.chosen_payment(who, *act, what),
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
            Some(CostTerm::Things {
                act: Act::Sacrifice,
                what: What::Chosen { any_of, .. },
            }) if let [part] = any_of.as_slice() => Some(EventPattern::Sacrifices {
                player: pay.who.clone(),
                object: part.filter.clone(),
            }),
            // CR 603.12: only a sacrifice's object has a reader.
            Some(CostTerm::Things { .. }) => return unaudited("reflexive trigger object payment"),
            _ => None,
        })
    }
}
