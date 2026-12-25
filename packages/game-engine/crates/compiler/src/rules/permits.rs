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
    Atom, Change, Follows, Permit, PermitHolder, PlayAction, PlayPrice, PlayerExpr, Pred, SetExpr,
    SpendAs, Then, Until, Uses, ZoneExpr,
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
    /// One of them, not each.
    one: bool,
}

impl Named {
    fn all(cards: SetExpr) -> Self {
        Self {
            cards,
            spell: Pred::default(),
            one: false,
        }
    }

    fn one(cards: SetExpr) -> Self {
        Self {
            one: true,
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
        Some(_) => return Err(place.refuse("turn-use-ledger")),
    };
    used(place, play, limit)
}

/// [`permits`] with this limit on their uses.
fn used(
    place: &mut Place<'_, '_>,
    play: &ast::CardPlayInstruction,
    limit: Option<Uses>,
) -> Result<Vec<Permit>, Failure> {
    let ast::CardPlayInstruction {
        who,
        action,
        what: _,
        from: _,
        from_among: _,
        alternative_cost,
        optional_alternative_cost,
        required_if_able,
        additional_costs,
        spell_abilities,
        timing,
        using_keyword,
        as_adventure,
        occurrence,
        // The carrier's own: a static's condition, an "if" sentence.
        condition,
        use_limit: _,
        mana_payment,
        riders,
    } = play;
    for (field, present) in [
        (
            "optional_alternative_cost",
            optional_alternative_cost.is_some(),
        ),
        ("required_if_able", required_if_able.is_some()),
        ("spell_abilities", spell_abilities.is_some()),
        ("timing", timing.is_some()),
        ("using_keyword", using_keyword.is_some()),
        ("as_adventure", as_adventure.is_some()),
        ("occurrence", occurrence.is_some()),
        (
            "condition",
            condition.is_some() && !matches!(place, Place::Static(_)),
        ),
    ] {
        if present {
            return Err(place.refuse(field));
        }
    }
    let action = match action {
        ast::CardPlayInstructionAction::Cast => PlayAction::Cast,
        ast::CardPlayInstructionAction::Play => PlayAction::Play,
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
        other => return Err(place.refuse(&format!("holder:{}", variant(other)))),
    };
    named(place, play, action, limit.is_some())?
        .into_iter()
        .map(|Named { cards, spell, one }| {
            let then = (riders.iter().flatten())
                .map(|rider| rider_then(place, rider, &spell))
                .collect::<Result<_, _>>()?;
            Ok(Permit {
                cards,
                who: holder.clone(),
                action,
                spell,
                price: price.clone(),
                spend,
                uses: limit.clone().or_else(|| one.then(Uses::once)),
                then,
            })
        })
        .collect()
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

fn named(
    place: &mut Place<'_, '_>,
    play: &ast::CardPlayInstruction,
    action: PlayAction,
    limited: bool,
) -> Result<Vec<Named>, Failure> {
    let (what, from) = (&*play.what, play.from.as_deref());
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
        return in_zones(place, what, from, action, limited);
    }
    match place {
        Place::Static(_) if play.from_among.is_some() => Err(place.refuse("from-among")),
        Place::Static(_) => Err(place.refuse("qualifier")),
        _ if from.is_some() => Err(place.refuse("from")),
        Place::Lasting(cx) => {
            // CR 601.3: "spells from among those exiled cards" is every one
            // of them, since a land card can't be cast (CR 305.9).
            let cards = match play.from_among.as_deref() {
                Some(cards) if action == PlayAction::Cast && any_spell(what) => cards,
                Some(_) => return Err(place.refuse("from_among")),
                None => what,
            };
            verbs::lasting_cards(cx, cards).map(|cards| vec![Named::all(cards)])
        }
        Place::Now(cx) => {
            let among = play.from_among.as_deref();
            verbs::offered_cards(cx, what, among).map(|(cards, spell, any_number)| {
                vec![Named {
                    cards,
                    spell,
                    one: !any_number,
                }]
            })
        }
    }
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

/// "Spells", with nothing else said about them.
fn any_spell(what: &ast::ObjectRef) -> bool {
    matches!(what, ast::ObjectRef::Each(each)
        if each.filter.cls == Some(ast::ObjectFilterCls::Spell)
            && crate::operands::present_fields(&each.filter) == ["cls"])
}

/// The zones "from your graveyard", "from the top of your library", "from
/// exile", or two of them, name.
pub(super) fn zones(
    place: &Place<'_, '_>,
    from: &ast::CardPlayInstructionFrom,
) -> Result<Vec<ZoneExpr>, Failure> {
    use ast::ObjectFilterZoneChangeHistoryFromZoneRefPosition::Top;
    let read = |zone: ast::Zone, owner: Option<&Owner>, position, depth: bool| {
        let of = place.you();
        match (zone, owner, position) {
            _ if depth => Err(place.refuse("zone")),
            (ast::Zone::Hand, Some(Owner::Your), None) => Ok(ZoneExpr::Hand { of }),
            // CR 401.5: only its top card.
            (ast::Zone::Library, Some(Owner::Your), Some(Top)) => Ok(ZoneExpr::Library { of }),
            (ast::Zone::Graveyard, Some(Owner::Your), None) => Ok(ZoneExpr::Graveyard { of }),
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
    let (spell, one) = match place {
        Place::Now(cx) => {
            let ast::ObjectRef::Filter(chosen) = what else {
                return Err(place.refuse(&format!("subject:{}", variant(what))));
            };
            let one = !verbs::chosen_count(chosen)?;
            (verbs::spell_quality(cx, &chosen.filter)?, one)
        }
        Place::Static(_) => {
            let filter =
                statics::one_or_each(what, limited).ok_or_else(|| place.refuse("limited-scope"))?;
            (statics::spells(filter, casts)?, false)
        }
        Place::Lasting(_) => {
            let ast::ObjectRef::Each(each) = what else {
                return Err(place.refuse(&format!("subject:{}", variant(what))));
            };
            (statics::spells(&each.filter, casts)?, false)
        }
    };
    Ok(zones
        .into_iter()
        .map(|zone| Named {
            cards: SetExpr::Matching {
                zone,
                filter: Pred::default(),
            },
            spell: spell.clone(),
            one,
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
/// none); X and hybrid reject.
fn price(
    place: &Place<'_, '_>,
    alternative: Option<&ast::CardPlayInstructionAlternativeCost>,
    additional: Option<&[ast::Cost]>,
) -> Result<Option<PlayPrice>, Failure> {
    use ast::CardPlayInstructionAlternativeCost as A;
    let (alternative, costs) = match (alternative, additional) {
        (None, None) => return Ok(None),
        (Some(A::WithoutManaCost(_)), None) => return Ok(Some(PlayPrice::free())),
        (Some(A::Pay(pay)), None) => (true, &pay.costs[..]),
        (None, Some(costs)) => (false, costs),
        _ => return Err(place.refuse("alternative_cost")),
    };
    let paid = crate::compose::costs::activation(costs)?;
    crate::compose::costs::printed_life(&paid)?;
    if paid.announces_mana() {
        return Err(place.refuse("cost-announcement"));
    }
    if !alternative && paid.mana.is_some() {
        return Err(place.refuse("cost"));
    }
    Ok(Some(match alternative {
        true => {
            let mana = paid.base_mana().into();
            PlayPrice::instead(kir::Cost::of(Some(mana), paid.terms))
        }
        false => PlayPrice::extra(paid),
    }))
}

/// CR 611.3: "If you do, it enters with [counters] / gains [ability]": what a
/// play under the permission does to the card it plays.
fn rider_then(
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
                tapped: None,
                counters: Some(counters),
            } = &**entry
            else {
                return Err(refuse("entry"));
            };
            let counters = (counters.iter())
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
                does: Follows::Enters { counters },
            })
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

/// CR 601.3, 116.2a: "you may play a land or cast [a spell] from your
/// graveyard" with one limit is one permit with one use for both: a card
/// played as a land, or cast as a spell that is no land (CR 300.2a).
pub(super) fn either(
    place: &mut Place<'_, '_>,
    choice: &ast::StaticEffectPlayPermissionChoice,
) -> Result<Vec<Permit>, Failure> {
    use ast::StaticEffectPlayPermissionChoiceUseLimit::Variant;
    use ast::StaticEffectPlayPermissionChoiceUseLimitVariant::Turn;
    let Variant(limit) = &*choice.use_limit else {
        return Err(place.refuse("use-limit"));
    };
    let Turn(limit) = &**limit else {
        return Err(place.refuse("use-limit"));
    };
    let [land, spell] = choice.permissions.as_slice() else {
        return Err(place.refuse("members"));
    };
    if [land, spell]
        .iter()
        .any(|one| one.use_limit.is_some() || one.condition.is_some())
    {
        return Err(place.refuse("qualifier"));
    }
    let limit = statics::turn_limit(limit.maximum, limit.during)?;
    let lands = used(place, land, Some(limit.clone()))?;
    let spells = used(place, spell, Some(limit))?;
    let kind = CardKind::Land;
    if lands.len() != spells.len() {
        return Err(place.refuse("members"));
    }
    lands
        .into_iter()
        .zip(spells)
        .map(|(land, mut spell)| {
            let mut played = std::mem::take(&mut spell.spell);
            let same = Permit {
                spell: land.spell.clone(),
                action: PlayAction::Play,
                ..spell
            } == land;
            if !same || !land.spell.0.contains(&Atom::Type { kind }) {
                return Err(place.refuse("members"));
            }
            played.0.push(Atom::NotType { kind });
            Ok(Permit {
                spell: Pred(vec![Atom::AnyOf {
                    alternatives: vec![land.spell.clone(), played],
                }]),
                ..land
            })
        })
        .collect()
}
