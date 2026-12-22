use super::cell;
use crate::*;

/// CR 601.2h: one fixed cohort, with no source exclusion or power threshold.
pub(super) fn fixed_sacrifice<A>(terms: &[CostTerm<ManaCost, A>]) -> bool {
    matches!(terms, [term] if term.chosen_object().is_some_and(|cost|
        cost.action == ChosenCostAction::Sacrifice && !cost.another
        && cost.minimum_power.is_none() && cost.valid()))
}

/// CR 118.5, 601.2f: fixed colored and generic mana.
pub(super) fn fixed_mana(mana: &ManaCost) -> bool {
    !mana.generic.is_negative() && !mana.colored.contains(&Color::C)
}

/// CR 601.2b,f,h: what one announcement of an optional cost pays: positive
/// mana, at most one fixed cohort, or both, which the payment multiplies by
/// the times announced.
fn optional_cost_terms(option: &CastOption) -> bool {
    let cohort = match option.terms.as_slice() {
        [] => option.mana.is_some(),
        [term] => term.chosen_object().is_some_and(|cost| {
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
        _ => false,
    };
    cohort
        && option.mana.as_ref().is_none_or(|mana| {
            fixed_mana(mana) && (mana.generic > Quantity::zero() || !mana.colored.is_empty())
        })
}

/// CR 601.2b, 702.33a: an additional cost the caster may announce wherever
/// the card is cast. Only buyback changes where the spell goes.
fn optional_extra(d: &Definition, option: &CastOption) -> bool {
    use CastKeyword::{Buyback, Casualty, Kicker, Offspring, Replicate, Squad};
    let then = (option.keyword == Some(Buyback)).then_some(CastDeparture::OwnerHand);
    matches!(
        option.keyword,
        None | Some(Buyback | Casualty | Kicker | Offspring | Replicate | Squad)
    ) && option.opens.is_empty()
        && option.then == then
        && match option.terms.as_slice() {
            [term] if term.chosen_counter_placement().is_some() => {
                !option.repeats()
                    && option.mana.is_none()
                    && d.required_terms().next().is_none()
                    && d.cast_options.iter().filter(|o| o.optional()).count() == 1
                    && ActivationCost(option.fixed_terms())
                        .validate_terms(FunctioningZone::Battlefield, false)
            }
            _ => optional_cost_terms(option),
        }
}

/// CR 601.2f-h: an additional cost of every cast: one chosen cohort of a
/// reviewed quality, or one positive or announced-X life payment (CR 107.3a,
/// 119.4).
fn required_extra(option: &CastOption) -> bool {
    option.keyword.is_none()
        && !option.repeats()
        && option.mana.is_none()
        && option.then.is_none()
        && matches!(option.terms.as_slice(), [term]
        if term.life().is_some_and(|life| match life {
            CostQuantity::Fixed(n) => *n > Quantity::zero(),
            CostQuantity::X => true,
        }) || term.chosen_object().is_some_and(|cost| {
            (cost.fixed_count() == Some(1) || cost.announces_x())
                && !cost.another
                && cost.minimum_power.is_none()
                && cost.valid_counting_x()
        }))
}

/// CR 601.2b, 601.2f-h: a spell's own additional costs: at most one required
/// cost and optional ones with distinct keywords (CR 702.33a). One cast
/// chooses at most one cohort. Costs of a graveyard cast are
/// `keywords::check_cast_keywords`' own.
pub(super) fn spell_costs(d: &Definition) -> bool {
    let extras = || {
        d.cast_options
            .iter()
            .filter(|option| option.optional() || option.required())
    };
    extras().filter(|option| option.required()).count() <= 1
        && extras()
            .filter(|option| option.chosen_object().is_some())
            .count()
            <= 1
        && extras().enumerate().all(|(n, option)| {
            option.usable_from.is_empty()
                && option.when.is_none()
                && option.becomes.is_none()
                && option.completion.is_none()
                && if option.required() {
                    required_extra(option)
                } else {
                    optional_extra(d, option)
                }
                && (option.keyword.is_none()
                    || !extras().take(n).any(|o| o.keyword == option.keyword))
        })
}

/// CR 118.9, 119.4, 601.2h: the terms a printed alternative cost pays in
/// place of the mana cost. A chosen object is the cast's only one, so the
/// spell's own costs then choose none.
pub(super) fn printed_alternative_terms(d: &Definition, option: &CastOption) -> bool {
    let terms = option.fixed_terms();
    let chosen = terms
        .iter()
        .filter(|term| term.chosen_object().is_some())
        .count();
    terms.len() == option.terms.len()
        && terms.iter().all(|term| match term {
            CostTerm::PayLife { amount } => *amount > Quantity::zero(),
            _ => term.chosen_object().is_some_and(|cost| {
                cost.action != ChosenCostAction::Tap
                    && cost.minimum_power.is_none()
                    && !cost.another
                    && cost.valid()
            }),
        })
        && option.mana.as_ref().is_none_or(fixed_mana)
        && chosen <= 1
        && (chosen == 0
            || d.cast_options
                .iter()
                .all(|o| !(o.optional() || o.required()) || o.terms.is_empty()))
}

pub(super) fn paid_cost_reads<'a>(c: &'a kir::Cond, out: &mut Vec<&'a PaidOptions>) {
    let Ok(()) = c.try_walk(&mut |c| {
        if let kir::Cond::Compare { .. } = c
            && let Some(paid) =
                kir::HistoryQuery::compared(c).and_then(|(query, _, _)| query.paid_options())
        {
            out.push(paid);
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

/// The paid options a node reads. The engine announces all
/// program targets whether or not a cost is paid, so a cost-gated branch
/// may read only a target announced either way: one `announced` (read
/// outside every cost-gated branch) or one both branches read. A target
/// only the paid branch reads is refused (CR 601.2c, 702.33d).
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
pub(super) fn cost_conditions<'a>(
    node: &'a kir::Node,
    announced: &BTreeSet<u32>,
    out: &mut Vec<&'a PaidOptions>,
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
