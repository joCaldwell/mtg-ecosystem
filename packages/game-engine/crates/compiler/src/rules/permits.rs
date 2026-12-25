//! CR 116.2a, 601.3, 608.2g, 611.2-3: "[player] may play/cast [cards] [from a
//! zone]" as one [`Permit`], whatever carries it: a static ability, a lasting
//! effect or the resolving instruction itself. The carrier only says how its
//! words name cards and what a rule forbids there; whatever a permit may not
//! say is refused by its check.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::statics::{self, StaticSite, fixed_value, gap};
use super::verbs::{self, StepCx};
use super::*;
use ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner as Owner;
use kir::{
    Atom, Change, Cond, Follows, Permit, PermitHolder, PlayAction, PlayPrice, PlayerExpr, Pred,
    SetExpr, SpendAs, Then, Until, Uses, ZoneExpr,
};

/// What carries the sentence.
pub(super) enum Place<'a, 'c> {
    /// CR 611.3: a static ability.
    Static(&'a StaticSite<'c>),
    /// CR 611.2: an effect that lasts.
    Lasting(&'a mut StepCx<'c>),
    /// CR 608.2g: the instruction, as it resolves.
    Now(&'a mut StepCx<'c>),
}

/// The cards a sentence names in one zone, and the spell each is cast as.
pub(super) struct Named {
    cards: SetExpr,
    spell: Pred,
    /// How many of them, if not each.
    uses: Option<Uses>,
}

impl Named {
    fn all(cards: SetExpr) -> Self {
        Self {
            cards,
            spell: Pred::default(),
            uses: None,
        }
    }

    fn one(cards: SetExpr) -> Self {
        Self {
            uses: Some(Uses::once()),
            ..Self::all(cards)
        }
    }
}

impl Place<'_, '_> {
    fn refuse(&self, what: &str) -> Failure {
        match self {
            Self::Static(_) => gap(&format!("play-permission:{what}")),
            Self::Lasting(_) => operand("play_permission", what),
            Self::Now(_) => operand("play_card", what),
        }
    }

    fn you(&self) -> PlayerExpr {
        match self {
            Self::Static(_) => PlayerExpr::static_controller(),
            Self::Lasting(cx) | Self::Now(cx) => PlayerExpr::you(cx.context),
        }
    }
}

/// The permit of each zone the sentence names; one if it names none.
pub(super) fn permits(
    place: &mut Place<'_, '_>,
    play: &ast::CardPlayInstruction,
) -> Result<Vec<Permit>, Failure> {
    let limit = match play.use_limit.as_deref() {
        None => None,
        Some(ast::CardPlayInstructionUseLimit::Turn(limit)) => {
            Some(statics::turn_limit(limit.maximum, limit.during)?)
        }
        // CR 611.2a: "you may cast a creature spell this turn", once for as
        // long as the permission lasts.
        Some(ast::CardPlayInstructionUseLimit::Permission(limit)) => Some(Uses {
            each_type: limit.per_type.is_some(),
            ..whole(crate::operands::fixed_count(&limit.maximum))
                .ok_or_else(|| place.refuse("use_limit"))?
        }),
    };
    let ast::CardPlayInstruction {
        who,
        action,
        what: _,
        from: _,
        from_among: _,
        alternative_cost,
        must,
        additional_costs,
        spell_abilities,
        timing,
        using_keyword,
        as_adventure,
        occurrence,
        // Read by `bounds`.
        condition: _,
        use_limit: _,
        mana_payment,
        riders,
    } = play;
    for (field, present) in [
        ("must", must.is_some()),
        ("spell_abilities", spell_abilities.is_some()),
        ("timing", timing.is_some()),
        ("occurrence", occurrence.is_some()),
    ] {
        if present {
            return Err(place.refuse(field));
        }
    }
    let action = match action {
        ast::CardPlayInstructionAction::Cast => PlayAction::Cast,
        ast::CardPlayInstructionAction::Play => PlayAction::Play,
    };
    let by = match (using_keyword, as_adventure) {
        (None, None) => None,
        (Some(keyword), None) => Some(cast_by(*keyword)),
        (None, Some(_)) => Some(kir::CastBy::Adventure),
        _ => return Err(place.refuse("using_keyword")),
    };
    let price = price(
        place,
        alternative_cost.as_deref(),
        additional_costs.as_deref(),
    )?;
    let spend = mana_payment.map(|payment| match payment {
        ast::CardPlayInstructionManaPayment::AnyColor => SpendAs::AnyColor,
        ast::CardPlayInstructionManaPayment::AnyType => SpendAs::AnyType,
    });
    let holder = match &**who {
        ast::PlayerRef::You(_) => PermitHolder::Is(place.you()),
        // CR 108.3, 611.2a: "its owner may cast it", each card by its owner.
        ast::PlayerRef::Owner(owner) if owner.of == play.what => PermitHolder::Owner,
        other => PermitHolder::Is(match place {
            Place::Static(_) => statics::player(other)?,
            Place::Lasting(cx) | Place::Now(cx) => verbs::pilot_player(cx, other)?,
        }),
    };
    let (when, quality) = bounds(place, play)?;
    named(place, play, action, limit.is_some())?
        .into_iter()
        .map(|named| {
            let Named {
                cards,
                mut spell,
                uses,
            } = named;
            spell.0.extend(quality.0.iter().cloned());
            let then = (riders.iter().flatten())
                .map(|rider| rider_then(place, rider, &spell))
                .collect::<Result<_, _>>()?;
            Ok(Permit {
                cards,
                who: holder.clone(),
                action,
                when: when.clone(),
                spell,
                by,
                price: price.clone(),
                spend,
                uses: limit.clone().or(uses),
                then,
            })
        })
        .collect()
}

/// So many plays for as long as the permission lasts.
fn whole(most: Option<u32>) -> Option<Uses> {
    Some(Uses {
        most: Some(kir::Amount::fixed(i64::from(
            most.filter(|most| *most > 0)?,
        ))),
        ..Uses::once()
    })
}

/// CR 118.9a: the keyword whose cost a sentence says to cast the card for.
fn cast_by(keyword: ast::CardPlayInstructionUsingKeyword) -> kir::CastBy {
    use ast::CardPlayInstructionUsingKeyword as K;
    kir::CastBy::Keyword(match keyword {
        K::Suspend => return kir::CastBy::Suspend,
        K::Warp => CastKeyword::Warp,
        K::Blitz => CastKeyword::Blitz,
        K::Mutate => CastKeyword::Mutate,
        K::Bestow => CastKeyword::Bestow,
    })
}

/// The one permit of a sentence that names its cards in one place.
pub(super) fn permit(
    mut place: Place<'_, '_>,
    play: &ast::CardPlayInstruction,
) -> Result<Permit, Failure> {
    let permits = permits(&mut place, play)?;
    <[Permit; 1]>::try_from(permits)
        .map(|[permit]| permit)
        .map_err(|_| place.refuse("zone"))
}

/// CR 601.3e: whether the condition is "if it's an instant spell", a quality
/// of the spell the card would be.
pub(crate) fn asks_spell(play: &ast::CardPlayInstruction) -> bool {
    matches!(play.condition.as_deref(), Some(ast::Condition::IsFilter(is))
        if is.time.is_none()
            && (is.what == play.what
                || matches!(&*is.what, ast::ObjectRef::It(_))
                    && verbs::plural(&play.what) == Some(false)))
}

/// CR 601.3e, 611.2b: a quality is a term of the spell; any other condition bounds a lasting permit and is
/// asked at each offer. A static's is its ability's own.
fn bounds(
    place: &mut Place<'_, '_>,
    play: &ast::CardPlayInstruction,
) -> Result<(Option<Cond>, Pred), Failure> {
    let none = (None, Pred::default());
    let Some(condition) = play.condition.as_deref() else {
        return Ok(none);
    };
    let (cx, lasts) = match place {
        Place::Static(_) => return Ok(none),
        Place::Lasting(cx) => (cx, true),
        Place::Now(cx) => (cx, false),
    };
    match condition {
        ast::Condition::IsFilter(is) if asks_spell(play) => {
            Ok((None, verbs::spell_quality(cx, &is.filter)?))
        }
        bound if lasts => verbs::as_long_as(cx, bound, None)
            .map(|when| (Some(when), Pred::default()))
            .ok_or_else(|| place.refuse("condition")),
        _ => Err(place.refuse("condition")),
    }
}

fn named(
    place: &mut Place<'_, '_>,
    play: &ast::CardPlayInstruction,
    action: PlayAction,
    limited: bool,
) -> Result<Vec<Named>, Failure> {
    // CR 608.2c-d: "up to two of those cards", "one of them": which ones is
    // chosen by playing them.
    if let ast::ObjectRef::FromPool(some) = &*play.what
        && !limited
        && some.group_constraints.is_none()
        && some.random.is_none()
    {
        let uses = match (&*some.count, crate::operands::fixed_count(&some.count)) {
            (ast::Amount::Chosen(any), _) if any.minimum == 0 && any.maximum.is_none() => None,
            (_, Some(1)) => Some(Uses::once()),
            (_, most) if some.up_to.is_some() => {
                Some(whole(most).ok_or_else(|| place.refuse("from_pool"))?)
            }
            _ => return Err(place.refuse("from_pool")),
        };
        let mut all = named_in(place, play, &some.pool, action, limited)?;
        for one in &mut all {
            one.uses.clone_from(&uses);
        }
        return Ok(all);
    }
    named_in(place, play, &play.what, action, limited)
}

/// The cards `what` names, `from` where the sentence says.
fn named_in(
    place: &mut Place<'_, '_>,
    play: &ast::CardPlayInstruction,
    what: &ast::ObjectRef,
    action: PlayAction,
    limited: bool,
) -> Result<Vec<Named>, Failure> {
    let (united, places);
    let (what, from) = match in_any_zone(what) {
        Some((cards, zones)) if play.from.is_none() => {
            (united, places) = (cards, zones);
            (&united, Some(&places))
        }
        _ => (what, play.from.as_deref()),
    };
    if let Some(from) = from
        && play.from_among.is_none()
    {
        // CR 113.6m, 201.5: "this card from your graveyard", the source.
        if own_card(what) {
            let source = zones(place, from)?.into_iter().map(|_| match place {
                Place::Now(_) => Named::one(SetExpr::source()),
                _ => Named::all(SetExpr::source()),
            });
            return Ok(source.collect());
        }
        if let ast::ObjectRef::Target(target) = what {
            return Ok(vec![target_card(place, what, target, from)?]);
        }
        if let ast::ObjectRef::Commander(_) = what {
            return Ok(vec![commander(place, what, from)?]);
        }
        if verbs::plural(what).is_none() {
            return in_zones(place, what, from, action, limited);
        }
    }
    let among = play.from_among.as_deref();
    let from = zones_of_named(place, from)?;
    let casts = action == PlayAction::Cast;
    match place {
        Place::Static(_) if from.is_some() => Err(place.refuse("from")),
        Place::Static(_) => {
            // CR 607.2a, 611.3a: "cards exiled with this", "spells from
            // among [cards]", whichever they are at the offer.
            let spell = match among {
                Some(_) => {
                    let filter = statics::one_or_each(what, limited)
                        .ok_or_else(|| place.refuse("limited-scope"))?;
                    asked(filter, casts)?
                }
                None => Pred::default(),
            };
            let cards = pool(among.unwrap_or(what)).unwrap_or_else(|| {
                Err(place.refuse(match among {
                    Some(_) => "from-among",
                    None => "qualifier",
                }))
            })?;
            Ok(vec![Named {
                spell,
                ..Named::all(cards)
            }])
        }
        Place::Lasting(cx) => {
            // CR 601.3e: "noncreature spells from among those cards".
            let spell = match (among, statics::one_or_each(what, limited)) {
                (None, _) => Pred::default(),
                (Some(_), Some(filter)) => asked(filter, casts)?,
                _ => return Err(place.refuse("from_among")),
            };
            let cards = verbs::lasting_cards(cx, among.unwrap_or(what), from.as_ref())?;
            Ok(vec![Named {
                spell,
                ..Named::all(cards)
            }])
        }
        Place::Now(cx) => {
            let named = verbs::offered_cards(cx, what, among, from.as_ref());
            named.map(|(cards, spell, any_number)| {
                vec![Named {
                    cards,
                    spell,
                    uses: (!any_number).then(Uses::once),
                }]
            })
        }
    }
}

/// CR 601.3e: what "a creature spell", or "a card with a counter on it" to
/// play, asks. CR 116.2a, 300.2a: "a land or [a spell]" is a card played as a
/// land, or cast as a spell that is no land.
fn asked(filter: &ast::ObjectFilter, casts: bool) -> Result<Pred, Failure> {
    if let (false, Some([land, spell])) = (casts, filter.any_of.as_deref())
        && spell.cls == Some(ast::ObjectFilterCls::Spell)
        && crate::operands::present_fields(filter) == ["any_of"]
    {
        let land = statics::spells(land, false)?;
        let mut spell = statics::spells(spell, true)?;
        let kind = CardKind::Land;
        if !land.0.contains(&Atom::Type { kind }) {
            return Err(gap("play-permission:members"));
        }
        spell.0.push(Atom::NotType { kind });
        return Ok(Pred(vec![Atom::AnyOf {
            alternatives: vec![land, spell],
        }]));
    }
    if casts || filter.cls != Some(ast::ObjectFilterCls::Card) {
        return statics::spells(filter, casts);
    }
    let card = ast::ObjectFilter {
        cls: None,
        ..filter.clone()
    };
    statics::spells(&crate::references::copied(filter, card), false)
}

/// The zone a sentence says its already named card is played from.
fn zones_of_named(
    place: &mut Place<'_, '_>,
    from: Option<&ast::CardPlayInstructionFrom>,
) -> Result<Option<ZoneExpr>, Failure> {
    let Some(from) = from else {
        return Ok(None);
    };
    <[ZoneExpr; 1]>::try_from(zones(place, from)?)
        .map(|[zone]| Some(zone))
        .map_err(|_| place.refuse("from"))
}

/// CR 607.2a, 404.1: the cards a static ability's words describe: the ones
/// its pair exiled, or some in the graveyards.
fn pool(cards: &ast::ObjectRef) -> Option<Result<SetExpr, Failure>> {
    if let Some(mut rest) = crate::compose::linked_exile::cards(cards) {
        rest.cls.take_if(|cls| *cls == ast::ObjectFilterCls::Card);
        return Some(statics::spells(&rest, false).map(SetExpr::linked));
    }
    let ast::ObjectRef::Each(each) = cards else {
        return None;
    };
    let zone = each.filter.zone.as_deref().filter(|zone| {
        zone.zone == ast::Zone::Graveyard
            && zone.position.is_none()
            && zone.depth.is_none()
            && matches!(zone.owner.as_deref(), None | Some(Owner::Any | Owner::Your))
    })?;
    let mut rest = each.filter.clone();
    rest.zone = None;
    rest.cls.take_if(|cls| *cls == ast::ObjectFilterCls::Card);
    let moved = rest.zone_change_history.take();
    let moved = moved
        .map(|moved| crate::operands::zone_change_history(&moved, Some(zone), "play-permission"));
    Some(statics::spells(&rest, false).and_then(|mut filter| {
        filter.0.extend(moved.transpose()?);
        let zone = match zone.owner.as_deref() {
            Some(Owner::Your) => ZoneExpr::Graveyard {
                of: PlayerExpr::static_controller(),
            },
            _ => ZoneExpr::Graveyards,
        };
        Ok(SetExpr::Matching { zone, filter })
    }))
}

/// CR 903.3d, 903.8: "your commander from the command zone"; with two there,
/// one of them.
fn commander(
    place: &Place<'_, '_>,
    what: &ast::ObjectRef,
    from: &ast::CardPlayInstructionFrom,
) -> Result<Named, Failure> {
    let ast::ObjectRef::Commander(commander) = what else {
        return Err(place.refuse("subject"));
    };
    let you = place.you();
    if crate::operands::fixed_count(&commander.count) != Some(1)
        || !matches!(*commander.owner, ast::PlayerRef::You(_))
        || !matches!(place, Place::Now(_))
        || !matches!(from, ast::CardPlayInstructionFrom::ZoneRef(at)
            if at.zone == ast::Zone::Command
                && at.owner.is_none()
                && at.position.is_none()
                && at.depth.is_none())
    {
        return Err(place.refuse("commander"));
    }
    Ok(Named::one(SetExpr::Matching {
        zone: ZoneExpr::Command { of: you.clone() },
        filter: Pred(vec![Atom::CommanderOf { player: you }]),
    }))
}

/// CR 201.5, 108.2: "this card" or "this [face type]" (the account's source
/// nouns) names the card itself; a spell, token, emblem or ability is no card
/// outside the battlefield.
fn own_card(what: &ast::ObjectRef) -> bool {
    !matches!(what, ast::ObjectRef::This(this)
        if matches!(this.noun.as_str(), "spell" | "token" | "emblem" | "ability"))
        && matches!(what, ast::ObjectRef::This(_))
        && crate::references::names_source(what)
}

/// CR 113.6m, 201.5: "this card from your graveyard", the ability's source.
pub(crate) fn casts_own_graveyard_card(effect: &ast::EffectPlayCard) -> bool {
    let play = &effect.instruction;
    own_card(&play.what)
        && play.from_among.is_none()
        && matches!(play.from.as_deref(),
            Some(ast::CardPlayInstructionFrom::ZoneRef(zone))
                if zone.zone == ast::Zone::Graveyard
                    && zone.position.is_none()
                    && zone.depth.is_none()
                    && zone.owner.as_deref() == Some(&Owner::Your))
}

/// The zones "from your graveyard", "from the top of your library", "from
/// exile", or two of them, name.
pub(super) fn zones(
    place: &mut Place<'_, '_>,
    from: &ast::CardPlayInstructionFrom,
) -> Result<Vec<ZoneExpr>, Failure> {
    use ast::ObjectFilterZoneChangeHistoryFromZoneRefPosition::Top;
    let mut read = |zone: ast::Zone, owner: Option<&Owner>, position: Option<_>, depth: bool| {
        // CR 608.2c: "their hand", "that player's graveyard".
        if let (Place::Now(cx) | Place::Lasting(cx), Some(Owner::ThatPlayer | Owner::Their)) =
            (&mut *place, owner)
            && !depth
            && position.is_none()
            && let Some(named) = crate::references::possessive(owner)
        {
            let of = verbs::answer(cx, &named)?;
            return match zone {
                ast::Zone::Hand => Ok(ZoneExpr::Hand { of }),
                ast::Zone::Graveyard => Ok(ZoneExpr::Graveyard { of }),
                _ => Err(place.refuse("zone")),
            };
        }
        let of = place.you();
        match (zone, owner, position) {
            _ if depth => Err(place.refuse("zone")),
            (ast::Zone::Hand, Some(Owner::Your), None) => Ok(ZoneExpr::Hand { of }),
            // CR 401.5: only its top card.
            (ast::Zone::Library, Some(Owner::Your), Some(Top)) => Ok(ZoneExpr::Library { of }),
            (ast::Zone::Graveyard, Some(Owner::Your), None) => Ok(ZoneExpr::Graveyard { of }),
            (ast::Zone::Graveyard, None | Some(Owner::Any), None) => Ok(ZoneExpr::Graveyards),
            (ast::Zone::Exile, None, None) => Ok(ZoneExpr::Exile),
            _ => Err(place.refuse("zone")),
        }
    };
    match from {
        ast::CardPlayInstructionFrom::ZoneRef(x) => {
            read(x.zone, x.owner.as_deref(), x.position, x.depth.is_some()).map(|zone| vec![zone])
        }
        ast::CardPlayInstructionFrom::AnyOf(zones) => (zones.any_of.iter())
            .map(|x| read(x.zone, x.owner.as_deref(), x.position, x.depth.is_some()))
            .collect(),
    }
}

/// CR 109.2a: "an artifact spell from your hand or graveyard": the cards, and
/// the zones each of the filter's alternatives only names.
fn in_any_zone(what: &ast::ObjectRef) -> Option<(ast::ObjectRef, ast::CardPlayInstructionFrom)> {
    let mut cards = what.clone();
    let ast::ObjectRef::Filter(chosen) = &mut cards else {
        return None;
    };
    let any_of = (chosen.filter.any_of.take()?.into_iter())
        .map(|part| match crate::operands::present_fields(&part)[..] {
            ["zone"] => part.zone.map(|zone| *zone),
            _ => None,
        })
        .collect::<Option<_>>()?;
    let zones = ast::CardPlayInstructionFromAnyOf { any_of };
    Some((cards, ast::CardPlayInstructionFrom::AnyOf(Box::new(zones))))
}

/// CR 601.3e, 611.2c, 611.3a: "[a] [cards] from [zones]": whatever is there
/// at the offer, asked as the spell it would be cast as.
fn in_zones(
    place: &mut Place<'_, '_>,
    what: &ast::ObjectRef,
    from: &ast::CardPlayInstructionFrom,
    action: PlayAction,
    limited: bool,
) -> Result<Vec<Named>, Failure> {
    let zones = zones(place, from)?;
    let casts = action == PlayAction::Cast;
    let (spell, uses) = match place {
        Place::Now(cx) => {
            let ast::ObjectRef::Filter(chosen) = what else {
                return Err(place.refuse(&format!("subject:{}", variant(what))));
            };
            let uses = (!verbs::chosen_count(chosen)?).then(Uses::once);
            (verbs::spell_quality(cx, &chosen.filter)?, uses)
        }
        Place::Static(_) => {
            let filter =
                statics::one_or_each(what, limited).ok_or_else(|| place.refuse("limited-scope"))?;
            (asked(filter, casts)?, None)
        }
        Place::Lasting(_) => {
            let filter = statics::one_or_each(what, limited)
                .ok_or_else(|| place.refuse(&format!("subject:{}", variant(what))))?;
            (asked(filter, casts)?, None)
        }
    };
    let mut cards: Vec<_> = (zones.into_iter())
        .map(|zone| SetExpr::Matching {
            zone,
            filter: Pred::default(),
        })
        .collect();
    if matches!(place, Place::Now(_)) && cards.len() > 1 {
        cards = vec![SetExpr::Union { parts: cards }];
    }
    Ok(cards
        .into_iter()
        .map(|cards| Named {
            cards,
            spell: spell.clone(),
            uses: uses.clone(),
        })
        .collect())
}

/// CR 601.2c: "target [card] from [a player's] graveyard": the printed zone
/// restricts the target itself.
fn target_card(
    place: &mut Place<'_, '_>,
    what: &ast::ObjectRef,
    target: &ast::ObjectRefTarget,
    from: &ast::CardPlayInstructionFrom,
) -> Result<Named, Failure> {
    let zone = match from {
        ast::CardPlayInstructionFrom::ZoneRef(zone)
            if zone.zone == ast::Zone::Graveyard
                && zone.position.is_none()
                && zone.depth.is_none()
                && target.filter.zone.is_none() =>
        {
            zone
        }
        _ => return Err(place.refuse("target_zone")),
    };
    let mut printed = what.clone();
    if let ast::ObjectRef::Target(card) = &mut printed {
        card.filter.zone = Some(Box::new(ast::ZoneRef {
            zone: zone.zone,
            position: None,
            depth: None,
            owner: zone.owner.clone(),
        }));
    }
    match place {
        Place::Static(_) => Err(place.refuse("target")),
        Place::Lasting(cx) => verbs::permitted_target(cx, &printed).map(Named::all),
        Place::Now(cx) => {
            verbs::offered_target(cx, &printed, target, zone.owner.as_deref()).map(Named::one)
        }
    }
}

/// CR 118.9, 601.2f-h: "without paying its mana cost", "by [cost] rather than
/// paying its mana cost" or "by [cost] in addition to paying its other
/// costs". An alternative's mana replaces the mana cost ({0} when it names
/// none).
fn price(
    place: &Place<'_, '_>,
    alternative: Option<&ast::CardPlayInstructionAlternativeCost>,
    additional: Option<&[ast::Cost]>,
) -> Result<Option<PlayPrice>, Failure> {
    use ast::CardPlayInstructionAlternativeCost as A;
    let costs = match (alternative, additional) {
        (None, None) => return Ok(None),
        (Some(A::WithoutManaCost(_)), None) => return Ok(Some(PlayPrice::free())),
        (Some(A::Pay(pay)), None) => &pay.costs[..],
        (None, Some(costs)) => {
            let paid = crate::compose::costs::activation(costs)?;
            crate::compose::costs::printed_life(&paid)?;
            if paid.mana.is_some() {
                return Err(place.refuse("cost"));
            }
            return Ok(Some(PlayPrice::extra(paid)));
        }
        _ => return Err(place.refuse("alternative_cost")),
    };
    let mut cost = instead_of_mana(costs)?;
    cost.mana.get_or_insert_with(|| ManaCost::default().into());
    Ok(Some(PlayPrice::instead(cost)))
}

/// CR 118.9, 601.2f-h: what is paid in place of a spell's mana cost, which
/// can be measured by the spell.
pub(super) fn instead_of_mana(costs: &[ast::Cost]) -> Result<kir::Cost, Failure> {
    let (value, stated): (Vec<_>, Vec<_>) = (costs.iter().cloned()).partition(pays_life_of_spell);
    let mut cost = match stated.is_empty() && !value.is_empty() {
        true => kir::Cost::default(),
        false => crate::compose::costs::activation(&stated)?,
    };
    crate::compose::costs::printed_life(&cost)?;
    cost.terms
        .extend(value.iter().map(|_| PlayPrice::life_of_spell()));
    Ok(cost)
}

/// CR 118.9, 202.3: "pay life equal to its mana value", of the spell cast.
fn pays_life_of_spell(cost: &ast::Cost) -> bool {
    matches!(cost, ast::Cost::PayLife(pay)
        if pay.multiplier.is_none()
            && matches!(&*pay.amount, ast::Amount::Attribute(read)
                if read.attribute == ast::PropertyConstraintProperty::ManaValue
                    && matches!(*read.of, ast::ObjectRef::It(_))))
}

/// CR 611.3: "If you do, it enters with [counters] / gains [ability]": what a
/// play under the permission does to the card it plays.
pub(super) fn rider_then(
    place: &Place<'_, '_>,
    rider: &ast::PlayRider,
    permitted: &Pred,
) -> Result<Then, Failure> {
    let refuse = |what: &str| place.refuse(&format!("rider:{what}"));
    let spell = |filter: Option<&ast::ObjectFilter>| -> Result<Pred, Failure> {
        let Some(filter) = filter else {
            return Ok(Pred::default());
        };
        // The printed noun may only repeat what the permission says.
        let mut spell = statics::spells(filter, true)?;
        spell.0.retain(|atom| !permitted.0.contains(atom));
        Ok(spell)
    };
    match rider {
        ast::PlayRider::Entry(entry) => {
            let ast::PlayRiderEntry {
                applies_to,
                tapped,
                counters,
            } = &**entry;
            let counters = (counters.iter().flatten())
                .map(|one| {
                    let counter = object_counter_kind(&one.counter.r#type)
                        .map_err(|_| refuse("counter-kind"))?;
                    if one.entrant.is_some() {
                        return Err(refuse("counters"));
                    }
                    Ok(kir::EntryCounter {
                        counter,
                        amount: kir::Amount::fixed(fixed_value(&one.count)?),
                        only: None,
                    })
                })
                .collect::<Result<_, _>>()?;
            Ok(Then {
                spell: spell(applies_to.as_deref())?,
                does: Follows::Enters {
                    tapped: tapped.is_some(),
                    counters,
                },
            })
        }
        ast::PlayRider::CostChange(cost) => {
            let opponents = match cost.caster.as_deref() {
                None | Some(ast::PlayerRef::You(_)) => false,
                Some(ast::PlayerRef::AnOpponent(_)) => true,
                Some(_) => return Err(refuse("caster")),
            };
            Ok(Then::always(Follows::Costs {
                change: statics::cost_change(&cost.change)?,
                opponents,
            }))
        }
        ast::PlayRider::GainAbilities(gains) => {
            let Place::Static(site) = place else {
                return Err(refuse("abilities"));
            };
            if !spell(gains.applies_to.as_deref())?.is_empty() {
                return Err(refuse("applies-to"));
            }
            let until = match gains.duration.as_deref() {
                None => Until::Indefinite,
                Some(ast::Duration::EndOfTurn(_)) => Until::EndOfTurn,
                Some(_) => return Err(refuse("duration")),
            };
            let [grant] = gains.abilities.as_slice() else {
                return Err(refuse("abilities"));
            };
            let change = match grant {
                // CR 611.2a: the effect of the play grants it, as a
                // resolving effect would, not the permission itself.
                ast::GainedAbility::Quoted(quote) => {
                    match crate::references::resolving_quoted(|| (site.quoted)(&quote.ability))? {
                        QuotedAbility::Triggered(ability) => Change::GrantAbility {
                            ability: kir::GrantedAbility::Triggered(ability),
                        },
                        _ => return Err(refuse("abilities")),
                    }
                }
                other => Change::AddKeywords {
                    keywords: vec![statics::keyword(other)?.into()],
                },
            };
            Ok(Then::gains(change, until, site.block))
        }
        other => Err(refuse(&variant(other))),
    }
}

/// CR 614.1a: "If a spell cast this way would be put into a graveyard, exile
/// it instead" is what the permission just before it does to its spells.
pub(super) fn exile_after(permit: Option<&mut Permit>) -> bool {
    let after = Then::always(Follows::ExiledInstead);
    match permit {
        Some(permit) if !permit.then.contains(&after) => {
            permit.then.push(after);
            true
        }
        _ => false,
    }
}
