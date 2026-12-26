use super::cell;
use crate::kir::{Cost, CostCardZone, CostN, CostTerm, Things};
use crate::*;

/// CR 118.5, 601.2f: fixed colored and generic mana.
pub(super) fn fixed_mana(mana: &ManaCost) -> bool {
    mana.is_valid() && !mana.colored.contains(&Color::C)
}

/// CR 118.9, 107.3a, 107.4e-f: the mana of an alternative cost, with the
/// symbols its caster announces. Other options state fixed mana only.
pub(in crate::kir) fn alternative_mana(cost: &Cost) -> bool {
    (cost.mana.as_ref()).is_none_or(|mana| {
        !mana.base.generic.is_negative() && mana.hybrid.iter().all(hybrid_symbol)
    })
}

/// CR 702.37a, 702.168a: what turning a card face up can cost: mana, and what
/// its controller can give up while they have priority.
pub(super) fn face_up_cost(cost: &Cost) -> bool {
    let chosen = matches!(
        cost.x,
        Some(kir::CostX::Chosen {
            least: None,
            most: None
        })
    );
    chosen == (cost.xs() > 0)
        && (cost.mana.is_some() || !cost.terms.is_empty())
        && (cost.mana.as_ref()).is_none_or(|mana| {
            fixed_mana(&mana.base) && !mana.by_tapping && mana.hybrid.iter().all(hybrid_symbol)
        })
        && cost.terms.iter().all(|term| match term {
            CostTerm::Life(n) => n.fixed().is_some_and(Quantity::is_positive),
            CostTerm::Things(things) => {
                things.valid() && !things.random && things.total().is_none()
            }
            _ => false,
        })
}

/// Fixed mana that isn't {0}.
fn some_mana(mana: &ManaCost) -> bool {
    fixed_mana(mana) && !mana.is_zero()
}

/// A cohort whose objects are paid beside the cast's other costs. A copy of
/// the spell knows its payer by them, so they are the payer's own.
fn cohort(cost: &Things) -> bool {
    !cost.excludes_source()
        && !cost.only_from(CostCardZone::AnyGraveyard)
        && cost.valid_counting_x()
}

/// CR 122.1, 601.2h: counters put on a chosen permanent of the caster's.
fn counter_placement(term: &CostTerm) -> bool {
    term.places_on_one()
        && Cost::of(None, vec![term.clone()]).valid_activation(FunctioningZone::Battlefield, false)
}

/// CR 601.2b,f,h: what one announcement of an optional cost pays: positive
/// mana, at most one cohort, or both, which the payment multiplies by the
/// times announced. An "any number" is announced once, by its objects.
fn optional_cost_terms(option: &CastOption) -> bool {
    let objects = match option.cost().terms.as_slice() {
        [] => option.cost().mana.is_some() && option.less.is_none(),
        [CostTerm::Life(CostN::Is(life))] => {
            life.as_fixed().is_some_and(Quantity::is_positive)
                && !option.repeats()
                && option.less.is_none()
        }
        [term] => term.things().is_some_and(|cost| {
            !cost.random
                && !cost.announces_x()
                && !(option.repeats()
                    && (matches!(cost.n, CostN::Any | CostN::UpTo(_)) || option.less.is_some()))
                && cohort(cost)
        }),
        _ => false,
    };
    objects
        && matches!(
            option.less,
            None | Some(PaidReduction::Each(_) | PaidReduction::Once(_))
        )
        && option
            .cost()
            .base()
            .is_none_or(|mana| match option.cost().xs() {
                0 => some_mana(mana),
                _ => fixed_mana(mana) && !option.repeats(),
            })
}

/// CR 118.8-9: what a cast option another permanent gives costs. The spell's
/// own mana cost is one of them (CR 702.56a).
pub(in crate::kir) fn given_cost_admitted(option: &CastOption) -> bool {
    if option.cost().announces_mana() {
        return false;
    }
    if option.cost().own_mana() {
        return option.price == ManaPrice::own().into();
    }
    match option.role {
        CastRole::Instead => {
            option.cost().base().is_some_and(fixed_mana) && given_terms(&option.cost().terms)
        }
        _ => optional_cost_terms(option),
    }
}

/// CR 601.2b, 702.33a: an additional cost the caster may announce wherever
/// the card is cast. Only buyback changes where the spell goes.
fn optional_extra(d: &Definition, option: &CastOption) -> bool {
    use CastKeyword::{
        Bargain, Behold, Buyback, Casualty, CollectEvidence, Conspire, Gift, Kicker, Offspring,
        Replicate, Squad, Teamwork,
    };
    let then = (option.keyword == Some(Buyback)).then_some(CastDeparture::OwnerHand);
    option.keyword.is_none_or(|keyword| {
        [
            Bargain,
            Behold,
            Buyback,
            Casualty,
            CollectEvidence,
            Conspire,
            Gift,
            Kicker,
            Offspring,
            Replicate,
            Squad,
            Teamwork,
        ]
        .contains(&keyword)
    }) && option.opens.is_empty()
        && option.then == then
        && option.opponent == (option.keyword == Some(Gift))
        && match option.cost().terms.as_slice() {
            // CR 702.174a: choosing the opponent is the whole cost.
            [] if option.opponent => {
                !option.repeats() && option.cost().mana.is_none() && option.less.is_none()
            }
            [term] if term.places_on_one() => {
                !option.repeats()
                    && option.cost().mana.is_none()
                    && option.less.is_none()
                    && !(d.cast_options.iter()).any(|o| o.required() || o.choice())
                    && d.cast_options.iter().filter(|o| o.optional()).count() == 1
                    && counter_placement(term)
            }
            _ => optional_cost_terms(option),
        }
}

/// CR 601.3b: "you may cast this spell as though it had flash if you pay
/// [cost] more": announced exactly when the cast needs it, so the spell has
/// nothing else its announcement can't do without.
fn flash_extra(d: &Definition, option: &CastOption) -> bool {
    option.timing == Some(CastTiming::Flash)
        && option.optional()
        && option.keyword.is_none()
        && !option.repeats()
        && option.less.is_none()
        && !option.picks_early()
        && d.hand_exile.is_none()
        && d.cast_options.iter().filter(|o| o.timing.is_some()).count() == 1
        && !d.cast_options.iter().any(|o| o.becomes.is_some())
        && !(d.modal_spell.as_ref()).is_some_and(|modal| modal.conditional_count.is_some())
}

/// CR 601.2c, 702.33g: paying this option gives the spell a whole program of
/// its own, with its own targets.
fn program_extra(d: &Definition, option: &CastOption) -> bool {
    option.optional()
        && !option.repeats()
        && option.timing.is_none()
        && d.modal_spell.is_none()
        && d.cast_options
            .iter()
            .filter(|o| o.becomes.is_some())
            .count()
            == 1
        && (d.spell.as_ref().zip(option.program())).is_some_and(|(base, paid)| {
            paid.timing == base.timing
                && paid.resolution == base.resolution
                && paid.functioning_zone == base.functioning_zone
        })
}

/// CR 601.2h: a term of an additional cost of every cast.
fn required_term(term: &CostTerm) -> bool {
    term.life().is_some_and(|life| match life {
        CostN::Is(n) => n.as_fixed().is_some_and(Quantity::is_positive),
        CostN::X => true,
        CostN::Any | CostN::UpTo(_) | CostN::All => false,
    }) || term
        .things()
        .is_some_and(|cost| !cost.picked_count() && cohort(cost))
        || counter_placement(term)
}

/// CR 601.2h: a term of every cast that takes all of something, beside none
/// that could change what there is to take.
fn takes_all_of(term: &CostTerm, beside: &[CostTerm]) -> bool {
    term.things().is_some_and(|cost| {
        cost.valid_taking_all()
            && !(beside.iter().filter(|other| !std::ptr::eq(*other, term)))
                .filter_map(CostTerm::things)
                .any(|other| other.random || cost.all_disturbed_by(other.act))
    })
}

/// CR 601.2b, 601.2f-h: an additional cost of every cast: mana, or up to two
/// terms paid together, one of which can announce X (CR 107.3a, 119.4).
fn required_extra(option: &CastOption) -> bool {
    !option.repeats()
        && match option.cost().base() {
            Some(mana) => {
                option.cost().terms.is_empty()
                    && if option.cost().xs() > 0 {
                        fixed_mana(mana)
                    } else {
                        some_mana(mana)
                    }
            }
            None => option.cost().xs() == 0 && matches!(option.cost().terms.len(), 1 | 2),
        }
        && option
            .cost()
            .terms
            .iter()
            .filter(|term| term.announces_x())
            .count()
            <= 1
        && (option.cost().terms.iter())
            .all(|term| required_term(term) || takes_all_of(term, &option.cost().terms))
}

/// CR 107.3a: this optional cost is all of the card that announces an X, so
/// the X is its own.
fn only_x(d: &Definition, option: &CastOption) -> bool {
    !d.announces_x()
        && (d.cast_options.iter())
            .all(|other| std::ptr::eq(other, option) || !other.cost().announces_x())
}

/// CR 118.8, 601.2b: one cost of a required choice: only mana, or one other.
fn one_of(cost: &kir::Cost) -> bool {
    match (cost.base(), cost.terms.as_slice()) {
        (Some(mana), []) => some_mana(mana),
        (None, [term]) => !term.announces_x() && required_term(term),
        _ => false,
    }
}

/// CR 601.2b, 601.2f-h: a spell's own additional costs: at most one required
/// cost or choice of one, and optional ones with distinct keywords (CR
/// 702.33a). One cast announces at most one cohort beside the ones it always
/// pays. Costs of a graveyard cast are `keywords::check_cast_keywords`' own.
pub(super) fn spell_costs(d: &Definition) -> bool {
    let extras = || {
        d.cast_options
            .iter()
            .filter(|option| option.announced_extra() || option.required())
    };
    let announced_cohorts = extras()
        .filter(|option| !option.required())
        .filter(|option| {
            option
                .price
                .0
                .iter()
                .any(|cost| cost.terms.things().is_some())
        })
        .count();
    extras().filter(|option| !option.optional()).count() <= 1
        && announced_cohorts <= 1
        && Things::totals_first(d.required_objects())
        && extras().filter(|o| !o.required()).all(|o| o.price.0.iter().all(|price| {
            Things::totals_first(d.required_objects().chain(price.terms.all_things()))
        }))
        // CR 701.67b: only the mana an option adds is told apart from the rest.
        && d.cast_options.iter().all(|option| {
            option.choice() && !option.price.0.iter().any(kir::Cost::by_tapping)
                || !option.choice() && option.price.0.len() == 1
        })
        && d.cast_options.iter().all(|option| {
            !option.cost().by_tapping()
                || option.cost().mana.is_some() && (option.announced_extra() || option.required())
        })
        && extras().enumerate().all(|(n, option)| {
            option.usable_from.is_empty()
                && (option.price.0.iter())
                    .all(|cost| cost.hybrid().is_empty())
                && (option.required() || !option.cost().announces_x() || only_x(d, option))
                && option.when.is_none()
                && (option.becomes.is_none() || program_extra(d, option))
                && option.completion.is_none()
                && (option.timing.is_none() || flash_extra(d, option))
                && if option.optional() {
                    optional_extra(d, option)
                } else {
                    option.keyword.is_none()
                        && !option.opponent
                        && option.then.is_none()
                        && option.less.is_none()
                        && option.opens.is_empty()
                        && if option.choice() {
                            option.price.0.iter().all(one_of)
                        } else {
                            required_extra(option)
                        }
                }
                // CR 702.33b: "Kicker [A] and/or [B]" is two kickers.
                && (option.keyword.is_none()
                    || option.keyword == Some(CastKeyword::Kicker) && !option.repeats()
                    || !extras().take(n).any(|o| o.keyword == option.keyword))
        })
}

/// CR 107.14, 119.4, 601.2h: a term paid in place of a mana cost.
pub(super) fn alternative_term(term: &CostTerm<Quantity>) -> bool {
    match term {
        CostTerm::Life(n) | CostTerm::Player { n, .. } => {
            n.fixed().is_some_and(Quantity::is_positive)
        }
        _ => {
            (term.things()).is_some_and(|cost| !cost.random && !cost.picked_count() && cohort(cost))
        }
    }
}

/// CR 118.9, 601.2f-h: what else a price pays that another card, or a
/// permission, gives a cast.
pub(in crate::kir) fn given_terms(terms: &kir::Terms) -> bool {
    let (value, rest): (Vec<_>, Vec<_>) =
        (terms.iter().cloned()).partition(|term| *term == kir::PlayPrice::life_of_spell());
    let terms = kir::Terms::from(rest);
    let fixed = terms.fixed();
    value.len() <= 1
        && fixed.len() == terms.len()
        && fixed.iter().all(alternative_term)
        && fixed.iter().filter(|term| term.things().is_some()).count() <= 1
}

/// CR 107.3a: the most an X of things can be is what there is to take, so
/// nothing else the cast pays may take from the same.
pub(super) fn lone_x(d: &Definition, option: &CastOption) -> bool {
    !option.cost().terms.announces_x() || d.required_objects().next().is_none()
}

/// CR 118.9, 119.4, 601.2h: the terms a printed alternative cost pays in
/// place of the mana cost. If they choose objects, no other option the caster
/// announces does.
pub(super) fn printed_alternative_terms(d: &Definition, option: &CastOption) -> bool {
    let terms = option.cost().terms.at_x(Some(&1.into()));
    let chosen = terms.iter().filter(|term| term.things().is_some()).count();
    terms.len() == option.cost().terms.len()
        && terms.iter().all(alternative_term)
        && alternative_mana(option.cost())
        && lone_x(d, option)
        && !option.opponent
        && chosen <= 1
        && (chosen == 0
            || d.cast_options
                .iter()
                .filter(|o| o.announced_extra())
                .flat_map(|o| &o.price.0)
                .all(|cost| cost.terms.things().is_none()))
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
/// Phyrexian symbol one color, or two, and its 2-life alternative.
pub(super) fn hybrid_symbol(symbol: &ColorHybridSymbol) -> bool {
    match symbol.colors[..] {
        [HybridPayment::Mana(a), HybridPayment::Mana(b)]
        | [
            HybridPayment::Mana(a),
            HybridPayment::Mana(b),
            HybridPayment::PayTwoLife,
        ] => a != b && a != Color::C && b != Color::C,
        [
            HybridPayment::Mana(a),
            HybridPayment::PayTwoLife | HybridPayment::PayTwoGeneric,
        ] => a != Color::C,
        _ => false,
    }
}
