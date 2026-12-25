//! Which kinds of thing a description names, and where they are (CR 109.2,
//! 115.1): a permanent, a spell or an ability, a card in a zone, or a player.
//! Each kind keeps its own terms.
use super::*;
use kir::{StackPlace, TargetKind};

fn refused(what: &str) -> Failure {
    operand("things", what)
}

/// Where one part of a description looks for its things.
#[derive(Clone, Copy, PartialEq)]
enum Site<'a> {
    Stack(StackPlace),
    Battlefield,
    /// The filter that says the zone.
    Cards(&'a ast::ObjectFilter),
}

impl<'a> Site<'a> {
    fn thing(self) -> Thing<'a> {
        match self {
            Self::Stack(place) if place.spells => Thing::Spell,
            Self::Stack(_) => Thing::Ability,
            Self::Battlefield => Thing::Permanent,
            Self::Cards(of) => Thing::Card(of.zone.as_deref()),
        }
    }

    /// Whether both name things of one place, however each says so.
    fn is(self, other: Self) -> bool {
        match (self, other) {
            (Self::Cards(one), Self::Cards(other)) => one.zone == other.zone,
            (one, other) => one == other,
        }
    }
}

/// What the words around a part say for it: "creature or legendary spell".
#[derive(Clone, Copy, Default)]
struct Said<'a> {
    cls: Option<ast::ObjectFilterCls>,
    zone: Option<&'a ast::ObjectFilter>,
}

impl<'a> Said<'a> {
    fn by(self, filter: &'a ast::ObjectFilter) -> Self {
        let off = |zone: &ast::ZoneRef| !battlefield(zone);
        Self {
            cls: filter.cls.or(self.cls),
            zone: match filter.zone.as_deref().is_some_and(off) {
                true => Some(filter),
                false => self.zone,
            },
        }
    }
}

/// CR 109.2, 601.2c: the kinds of thing `filter` names, the stack first.
/// Those alike but for their sort are one: "activated or triggered ability".
pub(crate) fn things(
    filter: &ast::ObjectFilter,
    at: &mut dyn Place,
) -> Result<Vec<TargetKind>, Failure> {
    let mut sites: Vec<(Site<'_>, Vec<Pred>)> = vec![];
    for (site, is) in parts(filter, Said::default(), at)? {
        match sites.iter_mut().find(|(other, _)| other.is(site)) {
            Some((_, alternatives)) => alternatives.push(is),
            None => sites.push((site, vec![is])),
        }
    }
    sites.sort_by_key(|(site, _)| match site {
        Site::Stack(_) => 0,
        Site::Battlefield => 1,
        Site::Cards(_) => 2,
    });
    let mut kinds: Vec<TargetKind> = vec![];
    let mut stack: Vec<(StackPlace, Pred)> = vec![];
    for (site, mut alternatives) in sites {
        let is = match alternatives.len() {
            1 => alternatives.remove(0),
            _ if alternatives.iter().any(Pred::is_empty) => Pred::default(),
            _ => Pred(vec![one_of(alternatives)]),
        };
        match site {
            Site::Stack(place) => match stack.iter_mut().find(|(_, other)| *other == is) {
                Some((alike, _)) => *alike = alike.or(place),
                None => stack.push((place, is)),
            },
            Site::Battlefield => kinds.push(TargetKind::permanent(is)),
            Site::Cards(of) => {
                let owner = at.owner(of)?;
                let zone = counted_zone(of.zone.as_deref(), owner, at)?;
                kinds.push(TargetKind::card(zone, is));
            }
        }
    }
    if (stack.iter().enumerate())
        .any(|(at, (place, _))| stack[..at].iter().any(|(other, _)| place.overlaps(other)))
    {
        return Err(refused("stack"));
    }
    kinds.splice(
        0..0,
        (stack.into_iter()).map(|(place, is)| TargetKind::stack(place, is)),
    );
    for (said, who) in [
        (filter.or_player, PlayerExpr::EachPlayer),
        (filter.or_opponent, PlayerExpr::opponents_of(at.you())),
    ] {
        match said {
            None => {}
            Some(true) => kinds.push(TargetKind::player(who)),
            Some(false) => return Err(refused("or_player")),
        }
    }
    Ok(kinds)
}

/// Each part of `filter` in a place of its own, with what the whole says of
/// all of them.
fn parts<'a>(
    filter: &'a ast::ObjectFilter,
    said: Said<'a>,
    at: &mut dyn Place,
) -> Result<Vec<(Site<'a>, Pred)>, Failure> {
    let taken = |apart| Taken { apart, first: true };
    if let Some(site) = site(filter, said)? {
        let is = terms(filter, site.thing(), at, 0, taken(None))?;
        return Ok(vec![(single(site, filter)?, is)]);
    }
    let arms = apart(filter).ok_or_else(|| refused("places"))?;
    let said = said.by(filter);
    // "Creature or legendary spell": the last one says it for all.
    let spell = |cls: &ast::ObjectFilterCls| *cls == ast::ObjectFilterCls::Spell;
    let said = Said {
        cls: said
            .cls
            .or(arms.last().and_then(|arm| arm.cls).filter(spell)),
        ..said
    };
    let mut found = vec![];
    for arm in arms {
        found.extend(parts(arm, said, at)?);
    }
    let mut shared: Vec<(Site<'_>, Pred)> = vec![];
    for (site, is) in &mut found {
        let known = (shared.iter()).find(|(other, _)| other.thing() == site.thing());
        let all = match known {
            Some((_, all)) => all.clone(),
            None => {
                let all = terms(filter, site.thing(), at, 0, taken(Some(arms)))?;
                shared.push((*site, all.clone()));
                all
            }
        };
        *site = single(*site, filter)?;
        is.0.extend(all.0);
    }
    Ok(found)
}

/// The one place all of `filter`'s things are in, if they share one.
fn site<'a>(filter: &'a ast::ObjectFilter, around: Said<'a>) -> Result<Option<Site<'a>>, Failure> {
    use ast::ObjectFilterAbilityKind::{Activated, Triggered};
    use ast::ObjectFilterCls::{Ability, Card, Spell};
    let said = around.by(filter);
    if let Some(kind) = filter.ability_kind {
        let place = StackPlace::default();
        return Ok(Some(Site::Stack(match kind {
            Activated => StackPlace {
                activated: true,
                ..place
            },
            Triggered => StackPlace {
                triggered: true,
                ..place
            },
            _ => return Err(refused("ability_kind")),
        })));
    }
    if said.zone.is_some() || filter.cls.is_some_and(|cls| cls != Ability && cls != Card) {
        return Ok(Some(match (said.zone, filter.cls) {
            (Some(zone), _) => Site::Cards(zone),
            (None, Some(Spell)) => Site::Stack(StackPlace::SPELLS),
            _ => Site::Battlefield,
        }));
    }
    if let Some(arms) = filter.any_of.as_deref().filter(|_| aims(filter).is_none()) {
        let mut sites = arms.iter().map(|arm| site(arm, said));
        let Some(first) = sites.next().transpose()?.flatten() else {
            return Ok(None);
        };
        for other in sites {
            if !other?.is_some_and(|other| other.is(first)) {
                return Ok(None);
            }
        }
        // Its arms say an ability's sort, and only one by one.
        return Ok(Some(first).filter(|first| first.thing() != Thing::Ability));
    }
    for part in filter.all_of.iter().flatten() {
        match site(part, said)? {
            Some(Site::Battlefield) => {}
            Some(inside) if inside.thing() != Thing::Ability => return Ok(Some(inside)),
            _ => return Ok(None),
        }
    }
    match said.cls {
        // CR 109.2a: a card has to be somewhere.
        Some(Card) => Err(refused("card")),
        // CR 113.1c: a bare "ability" is activated or triggered.
        Some(Ability) => Ok(Some(Site::Stack(StackPlace::ABILITIES))),
        Some(Spell) => Ok(Some(Site::Stack(StackPlace::SPELLS))),
        _ => Ok(Some(Site::Battlefield)),
    }
}

/// CR 115.9a: "with a single target" is about a spell's or ability's targets.
fn single<'a>(site: Site<'a>, filter: &ast::ObjectFilter) -> Result<Site<'a>, Failure> {
    match (site, filter.single_target) {
        (site, None) => Ok(site),
        (Site::Stack(place), Some(_)) => Ok(Site::Stack(StackPlace {
            chosen: Some(1),
            ..place
        })),
        _ => Err(refused("single_target")),
    }
}

/// The alternatives of a description, its own or those of the one conjunct
/// that has them.
fn apart(filter: &ast::ObjectFilter) -> Option<&[ast::ObjectFilter]> {
    if aims(filter).is_none()
        && let Some(arms) = filter.any_of.as_deref()
    {
        return Some(arms);
    }
    let mut groups = (filter.all_of.iter().flatten())
        .filter(|part| only_field(part) == Some("any_of") && aims(part).is_none());
    match (groups.next(), groups.next()) {
        (Some(group), None) => group.any_of.as_deref(),
        _ => None,
    }
}
