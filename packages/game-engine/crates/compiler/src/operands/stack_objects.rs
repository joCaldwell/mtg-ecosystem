//! Descriptions of spells and abilities on the stack, and of what they
//! target (CR 112.1, 113.1c, 115.9).
use super::*;
use ast::ObjectFilterCls::{Ability, Card, Source, Spell};
use mtg_contracts::kir::{StackPlace, TargetKind};
use std::borrow::Cow;

pub(super) fn invalid() -> Failure {
    unsupported(
        "effects.steps",
        "verb:stack-target:object classes or spell characteristics",
    )
}

/// CR 112.1, 113.1c, 115.1: a target that is a spell or an ability. Sorts
/// described alike are one kind, and the others each their own: "creature
/// spell, activated ability or triggered ability".
pub(crate) fn stack_kinds(
    filter: &ast::ObjectFilter,
    reads: &TargetReads<'_>,
) -> Result<Vec<TargetKind>, Failure> {
    let mut found: Vec<(StackPlace, Vec<Pred>)> = vec![];
    let mut plain = Cow::Borrowed(filter);
    let measures =
        |p: &ast::PropertyConstraint| !matches!(&*p.comparison.value, ast::Amount::Fixed(_));
    // A comparison with a computed number is about everything named.
    let measured = if plain.properties.iter().flatten().any(measures) {
        let measured = target_properties(filter, reads.announced, &reads.measured)?;
        plain.to_mut().properties = None;
        measured
    } else {
        vec![]
    };
    for (sorts, mut is) in sorts(&plain, reads.context, None)? {
        is.0.extend(measured.iter().cloned());
        match found.iter_mut().find(|(place, _)| *place == sorts) {
            Some((_, alternatives)) => alternatives.push(is),
            None => found.push((sorts, vec![is])),
        }
    }
    let mut kinds: Vec<(StackPlace, Pred)> = vec![];
    for (place, mut alternatives) in found {
        let is = if alternatives.iter().any(Pred::is_empty) {
            Pred::default()
        } else if alternatives.len() == 1 {
            alternatives.remove(0)
        } else {
            Pred(vec![one_of(alternatives)])
        };
        match kinds.iter_mut().find(|(_, other)| *other == is) {
            Some((alike, _)) => *alike = alike.or(place),
            None => kinds.push((place, is)),
        }
    }
    if (kinds.iter().enumerate())
        .any(|(at, (place, _))| kinds[..at].iter().any(|(other, _)| place.overlaps(other)))
    {
        return Err(invalid());
    }
    Ok(kinds
        .into_iter()
        .map(|(place, is)| TargetKind::stack(place, is))
        .collect())
}

/// Each alternative of a description: the sorts it names and its terms, with
/// what the whole says of all of them.
fn sorts(
    filter: &ast::ObjectFilter,
    context: Context,
    class: Option<ast::ObjectFilterCls>,
) -> Result<Vec<(StackPlace, Pred)>, Failure> {
    let mut plain = filter.clone();
    let class = plain.cls.or(class);
    let chosen = plain.single_target.take().map(|_| 1);
    let mut shared = vec![];
    if let Some(control) = plain.control.take() {
        shared.push(lower_control(&control, &PlayerExpr::you(context))?);
    }
    if class == Some(Spell) {
        plain.cls = class;
        let place = StackPlace {
            chosen,
            ..StackPlace::SPELLS
        };
        let mut is = lower_stack_spell_filter(&plain, context)?;
        is.0.extend(shared);
        return Ok(vec![(place, is)]);
    }
    let mut found = if let Some(kind) = plain.ability_kind.take() {
        plain.cls = None;
        let mut place = StackPlace::default();
        match kind {
            ast::ObjectFilterAbilityKind::Activated => place.activated = true,
            ast::ObjectFilterAbilityKind::Triggered => place.triggered = true,
            _ => return Err(invalid()),
        }
        vec![(place, Pred::default())]
    } else if let Some(arms) = alternatives(filter) {
        plain.cls = None;
        if aims(filter).is_none() {
            plain.any_of = None;
        }
        plain.all_of = None;
        // "Creature or legendary spell": the last one says it for all.
        let class = class.or(arms
            .last()
            .and_then(|arm| arm.cls)
            .filter(|cls| *cls == Spell));
        let mut found = vec![];
        for arm in arms {
            found.extend(sorts(arm, context, class)?);
        }
        found
    } else if plain.cls.take() == Some(Ability) {
        // CR 113.1c: a bare "ability" is activated or triggered.
        let place = StackPlace {
            activated: true,
            triggered: true,
            ..StackPlace::default()
        };
        vec![(place, Pred::default())]
    } else {
        return Err(invalid());
    };
    let described = |target: &_| lower_target_filter(target, &TargetReads::new(context, false));
    let mut terms = aimed(filter, described, context)?;
    (plain.targets, plain.targets_only) = (None, None);
    if aims(filter).is_some() {
        plain.any_of = None;
    }
    if let Some(source) = plain.ability_source.take() {
        if found.iter().any(|(place, _)| place.spells) {
            return Err(invalid());
        }
        terms.push(Atom::From {
            source: ability_source(&source)?,
        });
    }
    terms.append(&mut shared);
    if !present_fields(&plain).is_empty() {
        return Err(invalid());
    }
    for (place, is) in &mut found {
        place.chosen = place.chosen.or(chosen);
        is.0.extend(terms.iter().cloned());
    }
    Ok(found)
}

/// The sorts a description lists, alone or as its one conjunct.
fn alternatives(filter: &ast::ObjectFilter) -> Option<&[ast::ObjectFilter]> {
    let any = filter.any_of.as_deref().filter(|_| aims(filter).is_none());
    match (any, filter.all_of.as_deref()) {
        (Some(arms), None) => Some(arms),
        (None, Some(all @ [_])) => Some(all),
        _ => None,
    }
}

/// "That targets you or a creature you control": alternatives that say only
/// what is targeted.
pub(super) fn aims(filter: &ast::ObjectFilter) -> Option<&[ast::ObjectFilter]> {
    let arms = filter.any_of.as_deref()?;
    (!arms.is_empty() && arms.iter().all(|arm| only_field(arm) == Some("targets"))).then_some(arms)
}

/// CR 113.7: "from an artifact source".
fn ability_source(source: &ast::ObjectRef) -> Result<Pred, Failure> {
    let mut source = one_filter(source).ok_or_else(invalid)?.clone();
    match source.cls.take() {
        Some(Source) => lower_card_filter(&source),
        _ => Err(invalid()),
    }
}

/// CR 115.9b–c: "that targets …" and "that targets only …". `permanent` reads a permanent's description.
pub(super) fn aimed(
    filter: &ast::ObjectFilter,
    permanent: impl Fn(&ast::ObjectFilter) -> Result<Pred, Failure>,
    context: Context,
) -> Result<Vec<Atom>, Failure> {
    let any = (aims(filter).into_iter().flatten()).filter_map(|arm| arm.targets.as_deref());
    [
        (filter.targets.as_deref().into_iter().collect(), false),
        (any.collect(), false),
        (filter.targets_only.as_deref().into_iter().collect(), true),
    ]
    .into_iter()
    .filter(|(to, _): &(Vec<_>, _)| !to.is_empty())
    .map(|(to, only)| {
        let mut things = vec![];
        for to in to {
            things.extend(aim(to, &permanent, context)?);
        }
        Ok(Atom::Targets { things, only })
    })
    .collect()
}

fn aim(
    to: &ast::DamageHistoryPredicateSourceTo,
    permanent: &impl Fn(&ast::ObjectFilter) -> Result<Pred, Failure>,
    context: Context,
) -> Result<Vec<TargetKind>, Failure> {
    use ast::{Amount, ObjectRef, PlayerRef};
    let refused = || operand("filter", "targets");
    let object = match to {
        ast::DamageHistoryPredicateSourceTo::PlayerRef(player) => {
            let who = match &**player {
                PlayerRef::You(_) => PlayerExpr::you(context),
                PlayerRef::AnOpponent(_) => PlayerExpr::opponents(context),
                PlayerRef::APlayer(_) => PlayerExpr::EachPlayer,
                _ => return Err(refused()),
            };
            return Ok(vec![TargetKind::player(who)]);
        }
        ast::DamageHistoryPredicateSourceTo::ObjectRef(object) => &**object,
    };
    let filter = match object {
        ObjectRef::SelfObject(_) => None,
        ObjectRef::This(_) if crate::references::names_source(object) => None,
        ObjectRef::Filter(what)
            if what.up_to.is_none()
                && what.group_constraints.is_none()
                && what.random.is_none()
                && match &*what.count {
                    Amount::Fixed(count) => count.value == 1,
                    // "One or more creatures".
                    Amount::Chosen(count) => count.minimum == 1 && count.maximum.is_none(),
                    _ => false,
                } =>
        {
            Some(&what.filter)
        }
        _ => return Err(refused()),
    };
    let Some(filter) = filter else {
        return Ok(vec![TargetKind::permanent(Pred::source())]);
    };
    let mut filter = (**filter).clone();
    let player = filter.or_player.take();
    if player == Some(false) || filter.cls == Some(Card) {
        return Err(refused());
    }
    let mut things = vec![TargetKind::permanent(permanent(&filter)?)];
    things.extend(player.map(|_| TargetKind::player(PlayerExpr::EachPlayer)));
    Ok(things)
}
