use super::cell;
use crate::*;

/// CR 601.2h: one fixed cohort, with no source exclusion or power threshold.
pub(super) fn fixed_sacrifice<A>(terms: &[CostTerm<ManaCost, A>]) -> bool {
    matches!(terms, [term] if term.chosen_object().is_some_and(|cost|
        cost.action == ChosenCostAction::Sacrifice && !cost.another
        && cost.minimum_power.is_none() && cost.valid()))
}

/// CR 601.2b,f,h: what one announcement of an optional cost pays: at most
/// one positive mana term beside at most one fixed cohort, which the payment
/// multiplies by the times announced.
fn optional_cost_terms(terms: &[CostTerm]) -> bool {
    let (mut mana, mut cohorts) = (0, 0);
    let paid = terms.iter().all(|term| match term {
        CostTerm::Mana { cost } => {
            mana += 1;
            !cost.generic.is_negative()
                && !cost.colored.contains(&Color::C)
                && (cost.generic > Quantity::zero() || !cost.colored.is_empty())
        }
        _ => term.chosen_object().is_some_and(|cost| {
            cohorts += 1;
            matches!(
                cost.action,
                ChosenCostAction::Sacrifice
                    | ChosenCostAction::Tap
                    | ChosenCostAction::Discard
                    | ChosenCostAction::EXILE_FROM_GRAVEYARD
            ) && !cost.another
                && cost.minimum_power.is_none()
                && cost.valid()
        }),
    });
    paid && !terms.is_empty() && mana <= 1 && cohorts <= 1
}

/// CR 601.2b, 601.2f-h: a spell's own additional costs: one chosen
/// sacrifice of a reviewed quality or one positive or announced-X life
/// payment (CR 107.3a, 119.4), and optional fixed costs with distinct identities
/// (CR 702.33a). One cast chooses at most one cohort. No ability declares either.
pub(super) fn spell_costs(p: &SpellProgram, context: Context) -> bool {
    let cohorts = usize::from(p.printed_cost_object().is_some())
        + p.optional_additional_costs
            .iter()
            .filter(|c| c.chosen_object().is_some())
            .count();
    (p.additional_costs.is_empty() && p.optional_additional_costs.is_empty())
        || (context == Context::Spell
            && cohorts <= 1
            && matches!(p.additional_costs.as_slice(), [] | [_])
            && p.additional_costs.iter().all(|term| {
                term.life().is_some_and(|life| match life {
                    CostQuantity::Fixed(n) => *n > Quantity::zero(),
                    CostQuantity::X => true,
                }) || term.chosen_object().is_some_and(|cost| {
                    (cost.fixed_count() == Some(1) || cost.announces_x())
                        && !cost.another
                        && cost.minimum_power.is_none()
                        && cost.valid_counting_x()
                })
            })
            && p.optional_additional_costs
                .iter()
                .enumerate()
                .all(|(n, c)| {
                    !c.identity.is_empty()
                        && !matches!(
                            c.identity.as_str(),
                            crate::EVOKE_COST
                                | crate::DASH_COST
                                | crate::OVERLOAD_COST
                                | crate::MUTATE_COST
                                | crate::DISTURB_COST
                                | crate::SPECTACLE_COST
                                | crate::PRINTED_ALTERNATIVE_COST
                        )
                        && c.permanent_completion.is_none()
                        // CR 601.2b: only an alternative cost carries an
                        // offer condition; the core reads none here.
                        && c.condition.is_none()
                        && match c.terms.as_slice() {
                            [term] if term.chosen_counter_placement().is_some() => {
                                !c.repeatable
                                    && p.additional_costs.is_empty()
                                    && p.optional_additional_costs.len() == 1
                                    && ActivationCost(c.terms.clone())
                                        .validate_terms(FunctioningZone::Battlefield, false)
                            }
                            terms => optional_cost_terms(terms),
                        }
                        && !p.optional_additional_costs[..n]
                            .iter()
                            .any(|o| o.identity == c.identity)
                }))
}

/// CR 118.9, 119.4, 601.2h: the terms a printed alternative cost pays in
/// place of the mana cost. A chosen object is the cast's only one, so the
/// spell's own costs then choose none.
pub(super) fn printed_alternative_terms(terms: &[CostTerm], spell: Option<&SpellProgram>) -> bool {
    let (mut chosen, mut mana) = (0, 0);
    let terms_ok = terms.iter().all(|term| match term {
        // The core pays only the first mana term (`OptionalCostDeclaration::mana_term`).
        CostTerm::Mana { cost } => {
            mana += 1;
            !cost.generic.is_negative() && !cost.colored.contains(&Color::C)
        }
        CostTerm::PayLife { amount } => *amount > Quantity::zero(),
        CostTerm::Object {
            cost: ObjectCost::Chosen(cost),
        } => {
            chosen += 1;
            cost.action != ChosenCostAction::Tap
                && cost.minimum_power.is_none()
                && !cost.another
                && cost.valid()
        }
        _ => false,
    });
    terms_ok
        && mana <= 1
        && chosen <= 1
        && (chosen == 0
            || spell.is_some_and(|p| {
                p.additional_costs.is_empty()
                    && p.optional_additional_costs
                        .iter()
                        .all(|c| c.terms.iter().all(|t| matches!(t, CostTerm::Mana { .. })))
            }))
}

pub(super) fn paid_cost_reads<'a>(c: &'a kir::Cond, out: &mut Vec<&'a str>) {
    let Ok(()) = c.try_walk(&mut |c| {
        if let kir::Cond::Compare { .. } = c
            && let Some(identity) =
                kir::HistoryQuery::compared(c).and_then(|(query, _, _)| query.paid_identity())
        {
            out.push(identity);
        }
        Ok::<(), std::convert::Infallible>(())
    });
}

fn paid_gate(node: &kir::Node) -> bool {
    let kir::Node::If { condition, .. } = node else {
        return false;
    };
    let mut paid = vec![];
    paid_cost_reads(condition, &mut paid);
    !paid.is_empty()
}

/// `node` with every cost-gated branch emptied, at every depth (a gate
/// inside another `If`, `ForEach`, `Choose` or trigger program included).
pub(super) fn ungated(node: &kir::Node) -> kir::Node {
    fn strip(node: &mut kir::Node) {
        if paid_gate(node)
            && let kir::Node::If {
                then, otherwise, ..
            } = node
        {
            **then = kir::Node::Seq(vec![]);
            *otherwise = None;
        }
        let Ok(()) = node.try_children_mut(kir::Edges::ALL, &mut |child| {
            strip(child);
            Ok::<(), std::convert::Infallible>(())
        });
    }
    let mut node = node.clone();
    strip(&mut node);
    node
}

/// The optional-cost identities a node reads. The engine announces all
/// program targets whether or not a cost is paid, so a cost-gated branch
/// may read only a target announced either way: one `announced` (read
/// outside every cost-gated branch) or one both branches read. A target
/// only the paid branch reads is refused (CR 601.2c, 702.33d).
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
pub(super) fn cost_conditions<'a>(
    node: &'a kir::Node,
    announced: &BTreeSet<u32>,
    out: &mut Vec<&'a str>,
) -> Result<(), String> {
    node.try_walk(kir::Edges::RESOLUTION, &mut |node| match node {
        kir::Node::If {
            condition,
            then,
            otherwise,
        } => {
            let before = out.len();
            paid_cost_reads(condition, out);
            let then = kir::target_slots(then);
            let otherwise = otherwise
                .as_deref()
                .map(kir::target_slots)
                .unwrap_or_default();
            if out.len() != before
                && then
                    .symmetric_difference(&otherwise)
                    .any(|slot| !announced.contains(slot))
            {
                return cell("target", "cost_conditional_announcement");
            }
            Ok(())
        }
        // Later passes run only while `again` holds, so a paid-cost read in it
        // gates the body like an If condition does.
        kir::Node::Repeat { again, .. } => {
            paid_cost_reads(again, out);
            Ok(())
        }
        _ => Ok(()),
    })
}

/// CR 107.4e-f: a two-color hybrid symbol names two distinct colors and a
/// Phyrexian symbol one color and its 2-life alternative.
pub(super) fn hybrid_symbol(symbol: &ColorHybridSymbol) -> bool {
    match symbol.colors {
        [HybridPayment::Mana(a), HybridPayment::Mana(b)] => {
            a != b && a != Color::C && b != Color::C
        }
        [
            HybridPayment::Mana(a),
            HybridPayment::PayTwoLife | HybridPayment::PayTwoGeneric,
        ] => a != Color::C,
        _ => false,
    }
}
