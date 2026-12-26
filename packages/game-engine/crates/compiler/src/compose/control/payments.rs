use super::*;
use crate::operands::Printed;

impl Site<'_> {
    pub(super) fn player(&self, path: &str) -> Result<PlayerExpr, Failure> {
        self.named_player(path)?
            .ok_or_else(|| unsupported("compose.control", "unbound_player"))
    }

    /// CR 118.12a: the price a printed "if" or "unless" asks for.
    pub(super) fn asked_price(
        &self,
        path: &str,
        condition: &ast::ConditionPays,
        x: Option<kir::Amount>,
        siblings: &Siblings<'_>,
    ) -> Result<kir::Price, Failure> {
        let for_each = condition.multiplier.as_deref();
        let mut at = Asked {
            site: self,
            path,
            siblings: Some(siblings),
        };
        crate::compose::costs::resolving(&mut at, &condition.cost, for_each, x.map(kir::CostX::Is))
    }

    /// CR 107.3c: the X of such a price, where the sentence says what it is.
    pub(super) fn asked_x(&self, path: &str, x: &ast::Amount) -> Result<kir::Amount, Failure> {
        crate::operands::lower_number(
            &mut Asked {
                site: self,
                path,
                siblings: None,
            },
            x,
        )
    }

    /// CR 118.12a: "[B] unless [player] [does A]" is "[player] may [do A].
    /// If they don't, [B]". `A` when it is no cost: one permanent returned,
    /// whoever controls it, a card returned from a graveyard, or the
    /// sacrifice of a permanent the text names.
    pub(super) fn condition_action(
        &self,
        path: &str,
        condition: &ast::ConditionPays,
        payer: &PlayerExpr,
    ) -> Result<Option<Node>, Failure> {
        let ([cost], None, PlayerExpr::Is { .. } | PlayerExpr::ControllerOf { .. }) =
            (condition.cost.as_slice(), &condition.multiplier, payer)
        else {
            return Ok(None);
        };
        match cost {
            ast::Cost::Sacrifice(sacrifice)
                if !matches!(
                    *sacrifice.what,
                    ast::ObjectRef::Filter(_) | ast::ObjectRef::All(_)
                ) =>
            {
                let object = Asked {
                    site: self,
                    path,
                    siblings: None,
                }
                .object(&sacrifice.what)?;
                if object == Ref::Source {
                    return Ok(None);
                }
                Ok(Some(Node::Do(Verb::Sacrifice {
                    player: payer.clone(),
                    count: Some(kir::Amount::fixed(1)),
                    up_to: false,
                    what: SetExpr::One { object },
                })))
            }
            ast::Cost::Return(back) => Ok(self.returned(back, payer)),
            _ => Ok(None),
        }
    }

    fn returned(&self, back: &ast::CostReturn, payer: &PlayerExpr) -> Option<Node> {
        let ast::ObjectRef::Filter(what) = &*back.what else {
            return None;
        };
        let card = what.filter.cls == Some(ast::ObjectFilterCls::Card);
        let (set, count) = if card {
            let filter = &what.filter;
            let zone = filter.zone.as_deref()?;
            if !crate::compose::costs::your_graveyard(zone) {
                return None;
            }
            let count = kir::Amount::fixed(i64::from(crate::operands::fixed_count(&what.count)?));
            let mut at = Printed::by(payer.clone()).naming(self.vars);
            (crate::operands::set(filter, &mut at).ok()?, count)
        } else {
            let mut back = back.clone();
            let ast::ObjectRef::Filter(what) = &mut *back.what else {
                return None;
            };
            if what.filter.control.is_some() {
                return None;
            }
            what.filter.control = Some(ast::ObjectFilterControl::You);
            let cost =
                crate::compose::costs::chosen::lower(&ast::Cost::Return(Box::new(back))).ok()?;
            let count = kir::Amount::fixed(i64::from(cost.count()?));
            if cost.excludes_source() {
                return None;
            }
            let [part] = <[_; 1]>::try_from(cost.any_of).ok()?;
            (SetExpr::battlefield(part.filter), count)
        };
        let picked = self.vars.bind();
        Some(Node::Choose {
            chooser: kir::ChoiceBy::decision(payer.clone()),
            var: picked.id(),
            domain: kir::ChoiceDomain::Objects {
                set,
                minimum: count.clone(),
                maximum: count,
                together: None,
            },
            body: Box::new(Node::Do(Verb::Move {
                what: SetExpr::Pool {
                    pool: Ref::BoundVar { id: picked.id() },
                },
                to: kir::Destination::OwnerHand,
            })),
            keep: None,
        })
    }

    /// The payer the condition names; the cost's implicit payer, when the
    /// resolution records one, is the same player.
    pub(super) fn payer(&self, path: &str) -> Result<PlayerExpr, Failure> {
        let who = format!("{path}/who");
        let implicit = format!("{path}/cost/0/payer");
        let payer = self.player(&who)?;
        self.implicit_payer(&who, &implicit, &payer)?;
        Ok(payer)
    }

    /// A cost's implicit payer, when the resolution binds one, is exactly
    /// the explicit payer at `who`: the same reference repeated (CR
    /// 118.12a), or a binding that resolves to that player; any other
    /// binding contradicts it.
    pub(super) fn implicit_payer(
        &self,
        who: &str,
        path: &str,
        payer: &PlayerExpr,
    ) -> Result<(), Failure> {
        if self.resolution.binds(self.index, path)?
            && !self.resolution.repeats_ref(self.index, who, path)?
            && self.named_player(path)?.as_ref() != Some(payer)
        {
            return reject("payer_disagrees");
        }
        Ok(())
    }
}

/// CR 107.3: a mana payment whose first symbol is {X}.
pub(super) fn reads_x(costs: &[ast::Cost]) -> bool {
    match costs {
        [ast::Cost::Mana(mana)] => mana.symbols.first().is_some_and(|symbol| symbol == "X"),
        [ast::Cost::PayLife(life)] => matches!(*life.amount, ast::Amount::X(_)),
        _ => false,
    }
}

/// CR 107.3: the only constraint a payment prints on X, a maximum ("X
/// can't be greater than ...").
fn maximum(constraints: &[ast::VariableConstraint]) -> Option<&ast::Amount> {
    match constraints {
        [ast::VariableConstraint::Maximum(constraint)] => Some(&constraint.maximum),
        _ => None,
    }
}

/// What fixes the X of the optional payment `pay`, printed in `sentence`:
/// "pay {X}[, where X is less than or equal to ...]" (CR 107.3f) or "pay X
/// life, where X is ..." (CR 107.3c). `Ok(None)` when it prints no X, an
/// error when it prints any other definition or constraint.
pub(super) fn printed_x<'e>(
    sentence: &'e ast::Sentence,
    pay: &'e ast::EffectPayCost,
) -> Result<Option<PrintedX<&'e ast::Amount>>, ()> {
    let bindings = sentence.bindings.as_deref().unwrap_or_default();
    let constraints = pay.variable_constraints.as_deref().unwrap_or_default();
    if let Some(times) = pay.times.as_deref() {
        return match (pay.costs.as_slice(), bindings, constraints) {
            (costs @ [ast::Cost::Mana(_)], [], []) if !reads_x(costs) => {
                Ok(Some(PrintedX::Chosen(match times {
                    ast::EffectPayCostTimes::AnyNumber => None,
                    ast::EffectPayCostTimes::UpTo(most) => Some(&most.up_to),
                })))
            }
            _ => Err(()),
        };
    }
    match (pay.costs.as_slice(), bindings, constraints) {
        (costs, [], []) if !reads_x(costs) => Ok(None),
        (costs, [], constraints) if reads_x(costs) => match (constraints, maximum(constraints)) {
            ([], _) => Ok(Some(PrintedX::Chosen(None))),
            (_, maximum @ Some(_)) => Ok(Some(PrintedX::Chosen(maximum))),
            _ => Err(()),
        },
        ([ast::Cost::PayLife(life)], [binding], [])
            if life.multiplier.is_none()
                && matches!(*life.amount, ast::Amount::X(_))
                && binding.as_of.is_none() =>
        {
            Ok(Some(PrintedX::Is(&binding.value)))
        }
        _ => Err(()),
    }
}

/// CR 107.3f: the one payment of a block whose X its "If you do" sentence
/// reads: its sentence and step, and what fixes that X, there or in the
/// block's own "X can't be greater than ..." sentence (`constraints`).
pub(in super::super) fn priced_x<'e>(
    effects: &'e [ast::Sentence],
    constraints: Option<&'e [ast::VariableConstraint]>,
) -> Option<((usize, usize), PrintedX<&'e ast::Amount>)> {
    let mut paying = effects.iter().enumerate().filter_map(|(i, sentence)| {
        let (step, x) = pays_x(sentence, effects.get(i + 1))?;
        Some(((i, step), x))
    });
    let (at, x) = paying.next().filter(|_| paying.next().is_none())?;
    let Some(constraints) = constraints else {
        return Some((at, x));
    };
    let most = maximum(constraints)?;
    let once = matches!(&effects[at.0].steps[at.1],
        ast::Effect::PayCost(pay) if pay.times.is_none());
    (once && matches!(x, PrintedX::Chosen(None))).then_some((at, PrintedX::Chosen(Some(most))))
}

/// CR 118.12: "any player may", "unless an opponent pays": the players asked
/// in turn (CR 101.4). Everyone is asked, even after one of them did it.
/// Release notes: https://scryfall.com/card/eld/84/clackbridge-troll
pub(crate) fn asked(who: &ast::PlayerRef, context: kir::Context) -> Option<PlayerExpr> {
    match crate::operands::players(who, &mut Printed::of(context)) {
        Ok(crate::operands::Who::Some(group)) => Some(group),
        _ => None,
    }
}

/// CR 118.12a: a price printed in the condition at `path`. The board is
/// counted for this effect's controller, whoever pays.
struct Asked<'a> {
    site: &'a Site<'a>,
    path: &'a str,
    /// The instructions before it, where a number may read them.
    siblings: Option<&'a Siblings<'a>>,
}

impl crate::operands::Place for Asked<'_> {
    fn you(&self) -> PlayerExpr {
        PlayerExpr::you(self.site.context)
    }
    fn member(&self) -> u32 {
        self.site.vars.bind().id()
    }
    fn object(&mut self, what: &ast::ObjectRef) -> Result<Ref, Failure> {
        if crate::references::names_source(what) {
            return Ok(Ref::Source);
        }
        let at = crate::references::path(what).unwrap_or_else(|| self.path.into());
        if let Some(slot) = self.site.target_slot(&at)? {
            return Ok(Ref::Target { slot, member: None });
        }
        (self.site.mention_now(&at, false)?)
            .ok_or_else(|| unsupported("compose.control", "payment:object"))
    }
    fn vars(&self) -> Option<&crate::compose::vars::VarIds<'_>> {
        Some(self.site.vars)
    }
    /// CR 608.2h: "for each {E} paid this way".
    fn own(&mut self, amount: &ast::Amount) -> Result<Option<kir::Amount>, Failure> {
        let paid = |kind: &ast::AmountVariant| {
            matches!(kind, ast::AmountVariant::EnergyPaid(paid)
                if paid.scope == ast::ObjectRelationEventResultScope::ThisWay)
        };
        let (ast::Amount::Variant(kind), Some(siblings)) = (amount, self.siblings) else {
            return Ok(None);
        };
        let pays = |node: &Node| crate::rules::pays_amount(node, true);
        Ok((siblings.nodes.iter())
            .rposition(pays)
            .filter(|_| paid(kind))
            .map(|step| kir::Amount::Var {
                of: Ref::Past {
                    of: siblings.past(step),
                    role: kir::StepRole::Amount,
                    side: None,
                },
            }))
    }
    fn count(&mut self, of: &ast::ObjectFilter) -> Result<kir::Amount, Failure> {
        if let Some(revealed) = crate::rules::card_result::revealed_count(of, self)? {
            return Ok(revealed);
        }
        crate::operands::count(of, self)
    }
}
