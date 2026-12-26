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
    /// CR 109.2a: "cards that aren't on the battlefield".
    Outside,
    /// CR 702.62b: "suspended card".
    Suspended,
    /// CR 607.2a: "card exiled with this".
    Linked,
    /// CR 113.7, 609.7: "source", wherever it is.
    Source,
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
            Self::Outside | Self::Suspended | Self::Linked => Thing::Card(None),
            Self::Source => Thing::Source,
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

/// What a part's words say about where its things are.
enum Where<'a> {
    One(Site<'a>),
    /// Its alternatives are in different places.
    Apart,
    /// CR 109.2a: a card, which has to be somewhere.
    Unsaid,
}

/// The things of each place `filter` names, the stack first.
fn sites<'a>(
    filter: &'a ast::ObjectFilter,
    at: &mut dyn Place,
) -> Result<Vec<(Site<'a>, Pred)>, Failure> {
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
        _ => 2,
    });
    Ok((sites.into_iter())
        .map(|(site, mut alternatives)| {
            let is = match alternatives.len() {
                1 => alternatives.remove(0),
                _ if alternatives.iter().any(Pred::is_empty) => Pred::default(),
                _ => Pred(vec![one_of(alternatives)]),
            };
            (site, is)
        })
        .collect())
}

/// CR 109.2, 601.2c: the kinds of thing `filter` names, the stack first.
/// Those alike but for their sort are one: "activated or triggered ability".
pub(crate) fn things(
    filter: &ast::ObjectFilter,
    at: &mut dyn Place,
) -> Result<Vec<TargetKind>, Failure> {
    let mut kinds: Vec<TargetKind> = vec![];
    let mut stack: Vec<(StackPlace, Pred)> = vec![];
    // Battle cards are not admitted: "a player or battle" is a player.
    let battles = (filter.or_player.or(filter.or_opponent)).is_some()
        && strings(&filter.types) == ["battle"]
        && present_fields(filter).len() == 2;
    let sites = if battles { vec![] } else { sites(filter, at)? };
    for (site, is) in sites {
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
            Site::Outside => kinds.push(TargetKind::card(kir::ZoneExpr::NotBattlefield, is)),
            Site::Suspended | Site::Linked => {
                kinds.push(TargetKind::card(kir::ZoneExpr::Exile, is))
            }
            Site::Source => return Err(refused("source")),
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

/// The set `filter` names, in one zone or in several.
pub(crate) fn set(filter: &ast::ObjectFilter, at: &mut dyn Place) -> Result<SetExpr, Failure> {
    if everywhere(filter) {
        return Ok(SetExpr::Matching {
            zone: kir::ZoneExpr::Anywhere,
            filter: describe(filter, Thing::Permanent, at)?,
        });
    }
    let mut parts = (things(filter, at)?.into_iter())
        .map(|kind| {
            let zone = match kind.place {
                kir::Place::Battlefield => kir::ZoneExpr::Battlefield,
                kir::Place::Cards { zone } => zone,
                kir::Place::Stack {
                    holds: StackPlace::SPELLS,
                } => kir::ZoneExpr::Stack,
                _ => return Err(refused("set")),
            };
            let mut filter = kind.is;
            // CR 607.2a: a set of them is known by what exiled them.
            let linked = Atom::exiled_with_source();
            if zone == kir::ZoneExpr::Exile && filter.0.contains(&linked) {
                filter.0.retain(|atom| *atom != linked);
                return Ok(SetExpr::linked(filter));
            }
            Ok(SetExpr::Matching { zone, filter })
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(match parts.len() {
        1 => parts.remove(0),
        _ => SetExpr::Union { parts },
    })
}

/// The cards in your graveyard `filter` names, if it names only those.
pub(crate) fn your_graveyard_cards(
    filter: &ast::ObjectFilter,
    at: &mut dyn Place,
) -> Option<Result<SetExpr, Failure>> {
    let yours = filter
        .zone
        .as_deref()
        .map(crate::compose::costs::your_graveyard);
    (yours == Some(true) && filter.cls == Some(ast::ObjectFilterCls::Card)).then(|| set(filter, at))
}

/// CR 611.3a: whom a static ability reaches, for each zone `filter` names.
pub(crate) fn scopes(
    filter: &ast::ObjectFilter,
    at: &mut dyn Place,
) -> Result<Vec<kir::Scope>, Failure> {
    let parts = match set(filter, at)? {
        SetExpr::Union { parts } => parts,
        one => vec![one],
    };
    (parts.into_iter())
        .map(|part| match part {
            SetExpr::Matching {
                zone:
                    zone @ (kir::ZoneExpr::Battlefield
                    | kir::ZoneExpr::Stack
                    | kir::ZoneExpr::NotBattlefield),
                filter,
            } => Ok(kir::Scope::Matching {
                filter,
                member: None,
                zone,
            }),
            _ => Err(refused("scope")),
        })
        .collect()
}

/// CR 609.7a: the sources of damage `filter` names: a spell only on the
/// stack, and anything else wherever it is.
pub(crate) fn sources(
    filter: &ast::ObjectFilter,
    at: &mut dyn Place,
) -> Result<kir::Scope, Failure> {
    let mut sites = sites(filter, at)?;
    let (Some((site, filter)), true) = (sites.pop(), sites.is_empty()) else {
        return Err(refused("sources"));
    };
    let zone = match site {
        Site::Source | Site::Battlefield => kir::ZoneExpr::Battlefield,
        Site::Stack(StackPlace::SPELLS) => kir::ZoneExpr::Stack,
        _ => return Err(refused("sources")),
    };
    Ok(kir::Scope::Matching {
        filter,
        member: None,
        zone,
    })
}

/// CR 120.1, 122.1: the players and the permanents `filter` names.
pub(crate) fn recipients(
    filter: &ast::ObjectFilter,
    at: &mut dyn Place,
) -> Result<kir::EventRecipients, Failure> {
    let mut to = kir::EventRecipients {
        players: None,
        permanents: None,
    };
    for kind in things(filter, at)? {
        match kind.place {
            kir::Place::Battlefield => to.permanents = Some(kir::Scope::matching(kind.is)),
            kir::Place::Players { who } => to.players = Some(who),
            _ => return Err(refused("recipient")),
        }
    }
    Ok(to)
}

/// The description of a set, or of any one thing.
pub(crate) fn described(what: &ast::ObjectRef) -> Option<&ast::ObjectFilter> {
    match what {
        ast::ObjectRef::Filter(one)
            if fixed_count(&one.count) == Some(1)
                && one.up_to.is_none()
                && one.group_constraints.is_none()
                && one.random.is_none() =>
        {
            Some(&one.filter)
        }
        what => group_filter(what),
    }
}

/// The description of "all" or "each" of some things.
pub(crate) fn group_filter(what: &ast::ObjectRef) -> Option<&ast::ObjectFilter> {
    match what {
        ast::ObjectRef::All(all) => Some(&all.filter),
        ast::ObjectRef::Each(each) => Some(&each.filter),
        _ => None,
    }
}

/// Each part of `filter` in a place of its own, with what the whole says of
/// all of them.
fn parts<'a>(
    filter: &'a ast::ObjectFilter,
    said: Said<'a>,
    at: &mut dyn Place,
) -> Result<Vec<(Site<'a>, Pred)>, Failure> {
    let taken = |apart| Taken { apart, first: true };
    match site(filter, said)? {
        Where::One(site) => {
            let is = terms(filter, site.thing(), at, 0, taken(None))?;
            return Ok(vec![(single(site, filter)?, is)]);
        }
        Where::Unsaid => return Err(refused("card")),
        Where::Apart => {}
    }
    let arms = apart(filter, said)?.ok_or_else(|| refused("places"))?;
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

/// Where `filter`'s things are, by its own words and those `around` it.
fn site<'a>(filter: &'a ast::ObjectFilter, around: Said<'a>) -> Result<Where<'a>, Failure> {
    use ast::ObjectFilterAbilityKind::{Activated, Triggered};
    use ast::ObjectFilterCls::{Ability, Card, Source, Spell};
    let said = around.by(filter);
    if let Some(kind) = filter.ability_kind {
        let place = StackPlace::default();
        return Ok(Where::One(Site::Stack(match kind {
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
    if let Some(outside) = filter.outside_zone.as_deref() {
        return match said.cls {
            Some(Card) if said.zone.is_none() && *outside == battlefield_alone() => {
                Ok(Where::One(Site::Outside))
            }
            _ => Err(refused("outside_zone")),
        };
    }
    if strings(&filter.status)
        .iter()
        .any(|status| status == "suspended")
    {
        return Ok(Where::One(Site::Suspended));
    }
    if exiled_with_this(filter) && said.cls == Some(Card) && said.zone.is_none() {
        return Ok(Where::One(Site::Linked));
    }
    if said.zone.is_some() || filter.cls.is_some_and(|cls| cls != Ability && cls != Card) {
        return Ok(Where::One(match (said.zone, filter.cls) {
            (Some(zone), _) => Site::Cards(zone),
            (None, Some(Spell)) => Site::Stack(StackPlace::SPELLS),
            (None, Some(Source)) => Site::Source,
            _ => Site::Battlefield,
        }));
    }
    if let Some(arms) = filter.any_of.as_deref().filter(|_| aims(filter).is_none()) {
        let mut all: Option<Where<'_>> = None;
        for arm in arms {
            all = Some(match (all, site(arm, said)?) {
                (None, one) => one,
                (Some(Where::Unsaid), Where::Unsaid) => Where::Unsaid,
                // Its arms say an ability's sort, and only one by one.
                (Some(Where::One(one)), Where::One(other))
                    if one.is(other) && one.thing() != Thing::Ability =>
                {
                    Where::One(one)
                }
                _ => return Ok(Where::Apart),
            });
        }
        return Ok(all.unwrap_or(Where::Unsaid));
    }
    for part in filter.all_of.iter().flatten() {
        match site(part, said)? {
            Where::One(Site::Battlefield) | Where::Unsaid => {}
            Where::One(inside) if inside.thing() == Thing::Ability => return Ok(Where::Apart),
            elsewhere => return Ok(elsewhere),
        }
    }
    Ok(match said.cls {
        Some(Card) => Where::Unsaid,
        // CR 113.1c: a bare "ability" is activated or triggered.
        Some(Ability) => Where::One(Site::Stack(StackPlace::ABILITIES)),
        Some(Spell) => Where::One(Site::Stack(StackPlace::SPELLS)),
        _ => Where::One(Site::Battlefield),
    })
}

fn battlefield_alone() -> ast::ZoneRef {
    ast::ZoneRef {
        zone: ast::Zone::Battlefield,
        position: None,
        depth: None,
        owner: None,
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

/// The alternatives of a description that are in different places: its own,
/// or those of the one conjunct that has them.
fn apart<'a>(
    filter: &'a ast::ObjectFilter,
    around: Said<'a>,
) -> Result<Option<&'a [ast::ObjectFilter]>, Failure> {
    if aims(filter).is_none()
        && let Some(arms) = filter.any_of.as_deref()
    {
        return Ok(Some(arms));
    }
    let said = around.by(filter);
    let mut found = None;
    for part in filter.all_of.iter().flatten() {
        let group = only_field(part) == Some("any_of") && aims(part).is_none();
        if group && matches!(site(part, said)?, Where::Apart) {
            if found.is_some() {
                return Ok(None);
            }
            found = part.any_of.as_deref();
        }
    }
    Ok(found)
}
