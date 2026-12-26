//! Game prohibitions, player rules and additional triggers (CR 101.2, 602.5, 603.2d).
use super::*;

/// CR 101.2: a static "can't". A window ("during ...") is read only by the
/// player rules (cast and activate); every other prohibition with one
/// rejects by name.
pub(super) fn game_prohibition(
    x: &ast::GameProhibition,
    site: &StaticSite<'_>,
) -> Result<StaticAbility, Failure> {
    Ok(match x {
        ast::GameProhibition::PreventDamage(x) if x.when.is_none() => rule(
            FunctioningZone::Battlefield,
            Rule::Off {
                what: GameRule::Prevention {
                    event: damage_event(x.kind, x.by.as_deref(), x.to.as_deref(), None, site)?,
                },
            },
            None,
        ),
        // CR 602.5: a ban that names who can't activate restricts players.
        ast::GameProhibition::Activate(x) if x.who.is_some() => {
            let (who, action) = activate_prohibition(x).map_err(|code| gap(&code))?;
            rule(
                FunctioningZone::Battlefield,
                players_cant(whom(who)?, action),
                window(x.when.as_deref())?,
            )
        }
        // CR 602.5: sources known by name alone are in any zone, so the ban
        // is one on every player.
        ast::GameProhibition::Activate(x) if x.when.is_none() && banned_by_name(x) => {
            let action = banned_activation(x).map_err(|code| gap(&code))?;
            rule(
                FunctioningZone::Battlefield,
                players_cant(PlayerExpr::EachPlayer, action),
                None,
            )
        }
        ast::GameProhibition::Activate(x) => rule(
            FunctioningZone::Battlefield,
            activation_prohibition(x)?,
            None,
        ),
        ast::GameProhibition::Variant0(x) => cast_prohibition_rule(x)?,
        ast::GameProhibition::EnterBattlefield(x) if x.when.is_none() => {
            let ast::ObjectRef::Each(each) = &*x.what else {
                return Err(gap("prohibit:enter"));
            };
            let (cards, from) = entrants(&each.filter)?;
            rule(
                FunctioningZone::Battlefield,
                cant(Scope::matching(cards), Deed::Enter { from }),
                None,
            )
        }
        _ => return Err(gap("prohibit")),
    })
}

/// CR 602.5, 605.1a, 109.2: "Activated abilities of [permanents] can't be
/// activated [unless they're mana abilities]." The rule restricts objects;
/// a ban that names who can't activate is a player rule
/// ([`activate_prohibition`]). A window without a player rejects by name.
fn activation_prohibition(x: &ast::GameProhibitionActivate) -> Result<Rule, Failure> {
    if x.when.is_some() {
        return Err(gap("prohibit:activate:window"));
    }
    let (abilities, source) = banned_abilities(x).map_err(|code| gap(&code))?;
    let source = source.ok_or_else(|| gap("prohibit:activate:unsourced"))?;
    Ok(cant(
        scope(source, false)?,
        Deed::Activate {
            abilities,
            sources: None,
        },
    ))
}

/// CR 602.5, 605.1a: the activated abilities a printed ban names, and the
/// description of their source if it prints one. The loyalty and {T}-cost
/// qualifiers and "only mana abilities" reject by name.
pub(in crate::rules) fn banned_abilities(
    x: &ast::GameProhibitionActivate,
) -> Result<(ActivationBan, Option<&ast::ObjectRef>), String> {
    let ast::ObjectRef::Each(each) = &*x.abilities else {
        return Err("prohibit:activate:abilities".into());
    };
    let filter = &*each.filter;
    let fields = crate::operands::present_fields(filter);
    for (field, code) in [
        ("loyalty_ability", "prohibit:activate:loyalty"),
        ("tap_in_cost", "prohibit:activate:tap-in-cost"),
    ] {
        if fields.contains(&field) {
            return Err(code.into());
        }
    }
    if filter.cls != Some(ast::ObjectFilterCls::Ability)
        || filter.ability_kind != Some(ast::ObjectFilterAbilityKind::Activated)
        || fields.iter().any(|field| {
            !matches!(
                *field,
                "cls" | "ability_kind" | "ability_source" | "mana_ability"
            )
        })
    {
        return Err("prohibit:activate:abilities".into());
    }
    let abilities = match filter.mana_ability {
        None => ActivationBan::All,
        Some(false) => ActivationBan::NonMana,
        Some(true) => return Err("prohibit:activate:mana-only".into()),
    };
    let source = filter.ability_source.as_deref();
    Ok((abilities, source))
}

/// CR 602.5, 101.2: the player and action of "[players] can't activate
/// [abilities] [of sources]", shared by the static rule and the resolving
/// install, which each lower the player and its window and reject with
/// their own prefix. No source description is every zone; a type
/// description with no zone is a battlefield permanent (CR 109.2), read by
/// [`kir::Pred::matches_characteristics`]. "Cards" or a zone rejects by name.
pub(in crate::rules) fn activate_prohibition(
    x: &ast::GameProhibitionActivate,
) -> Result<(&ast::PlayerRef, Deed), String> {
    let who = x.who.as_deref().ok_or("prohibit:activate:activator")?;
    Ok((who, banned_activation(x)?))
}

/// "Sources with the chosen name".
fn by_name(filter: &ast::ObjectFilter) -> bool {
    filter.cls == Some(ast::ObjectFilterCls::Source) && filter.chosen_name.is_some()
}

fn banned_by_name(x: &ast::GameProhibitionActivate) -> bool {
    matches!(banned_abilities(x), Ok((_, Some(ast::ObjectRef::Each(each)))) if by_name(&each.filter))
}

fn banned_activation(x: &ast::GameProhibitionActivate) -> Result<Deed, String> {
    let (abilities, source) = banned_abilities(x)?;
    let sources = match source {
        None => None,
        Some(ast::ObjectRef::Each(each)) if each.filter.cls.is_none() || by_name(&each.filter) => {
            let filter = Printed::rule()
                .describe(&each.filter, Thing::Source)
                .map_err(|e| format!("prohibit:activate:sources:{}", e.reason))?;
            if !filter.told_card() {
                return Err("player_restriction:activate:sources".into());
            }
            Some(filter)
        }
        Some(other) => return Err(format!("prohibit:activate:sources:{}", variant(other))),
    };
    Ok(Deed::Activate { abilities, sources })
}

/// CR 603.2d: "If [event] causes a triggered ability of a permanent you
/// control to trigger, that ability triggers an additional time." The
/// count is read where the event's triggers are collected, from the
/// statics just after the event, or before one that looks back (CR 603.10).
/// "If a triggered ability of [permanents] triggers" names no cause.
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
pub(super) fn additional_triggers(
    effect: &ast::StaticEffectAdditionalTriggers,
    site: &StaticSite<'_>,
) -> Result<StaticAbility, Failure> {
    let ast::StaticEffectAdditionalTriggers {
        abilities,
        cause,
        additional,
        condition,
    } = effect;
    if condition.is_some() {
        return Err(gap("additional-triggers:condition"));
    }
    if abilities.cls != Some(ast::ObjectFilterCls::Ability)
        || abilities.ability_kind != Some(ast::ObjectFilterAbilityKind::Triggered)
        || present_fields(abilities) != ["cls", "ability_kind", "ability_source"]
    {
        return Err(gap("additional-triggers:abilities"));
    }
    let Some(source) = abilities.ability_source.as_deref() else {
        return Err(gap("additional-triggers:abilities"));
    };
    let affects = match source {
        ast::ObjectRef::Filter(source) => {
            let ast::ObjectRefFilter {
                filter,
                count,
                up_to: None,
                group_constraints: None,
                random: None,
            } = &**source
            else {
                return Err(gap("additional-triggers:ability-source"));
            };
            if !matches!(&**count, ast::Amount::Fixed(one) if one.value == 1) {
                return Err(gap("additional-triggers:ability-source"));
            }
            matching(filter, false)?
        }
        // "of equipped creature"
        ast::ObjectRef::Variant29(_) => scope(source, false)?,
        _ => return Err(gap("additional-triggers:ability-source")),
    };
    let cause = cause.as_deref().map(|cause| (site.cause)(cause));
    let cause = cause.transpose()?;
    if (cause.as_ref()).is_some_and(|cause| kir::check_trigger_cause(cause).is_err()) {
        return Err(gap("additional-triggers:cause"));
    }
    let count = u32::try_from(*additional)
        .ok()
        .filter(|n| *n > 0)
        .ok_or_else(|| gap("additional-triggers:count"))?;
    Ok(rule(
        FunctioningZone::Battlefield,
        Rule::AdditionalTriggers {
            affects,
            cause,
            count,
        },
        None,
    ))
}

/// CR 603.2: "[Event] doesn't cause abilities [of permanents] to trigger."
pub(super) fn trigger_suppression(
    effect: &ast::StaticEffectTriggerSuppression,
    site: &StaticSite<'_>,
) -> Result<StaticAbility, Failure> {
    let ast::StaticEffectTriggerSuppression { abilities, cause } = effect;
    let affects = match (&present_fields(abilities)[..], &abilities.ability_source) {
        (["cls"], None) => None,
        (["cls", "ability_source"], Some(source)) => match &**source {
            ast::ObjectRef::Each(each) => Some(matching(&each.filter, false)?),
            _ => return Err(gap("trigger-suppression:ability-source")),
        },
        _ => return Err(gap("trigger-suppression:abilities")),
    };
    if abilities.cls != Some(ast::ObjectFilterCls::Ability) {
        return Err(gap("trigger-suppression:abilities"));
    }
    let Some(cause) = cause else {
        return Err(gap("trigger-suppression:no-cause"));
    };
    let cause = (site.cause)(cause)?;
    if kir::check_trigger_cause(&cause).is_err() {
        return Err(gap("trigger-suppression:cause"));
    }
    Ok(rule(
        FunctioningZone::Battlefield,
        Rule::NoTriggers { cause, affects },
        None,
    ))
}

/// CR 702.11c, 702.18a: "You have hexproof" / "Players have shroud". Only
/// hexproof and shroud have a player runtime; any other player keyword,
/// "hexproof from" included, is refused by name.
pub(super) fn player_keywords(
    value: &ast::StaticEffectPlayerAbilities,
) -> Result<StaticAbility, Failure> {
    let keywords = value
        .abilities
        .iter()
        .map(|grant| match keyword(grant)? {
            k @ (KeywordAbility::Hexproof | KeywordAbility::Shroud) => Ok(k),
            other => Err(gap(&format!("player-abilities:{other:?}"))),
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rule(
        FunctioningZone::Battlefield,
        Rule::PlayerKeywords {
            player: whom(&value.who)?,
            keywords,
        },
        None,
    ))
}

/// CR 101.2: a rule about what players can or can't do. "Can't" rules
/// lower to one `Rule::Cant` per printed clause; the parser gives
/// "Your life total can't change" as its two clauses (CR 119.7, 119.8).
pub(super) fn player_rule(value: &ast::PlayerRule) -> Result<StaticAbility, Failure> {
    if let ast::PlayerRule::MaximumHandSize(x) = value {
        return Ok(rule(
            FunctioningZone::Battlefield,
            Rule::MaximumHandSize {
                player: whom(&x.who)?,
                change: hand_size(x)?,
            },
            None,
        ));
    }
    if let ast::PlayerRule::KeepUnspentMana(kept) = value {
        use ast::PlayerRuleKeepUnspentManaMana as Mana;
        let mana = match kept.mana {
            Mana::Any => ManaTest::ANY,
            Mana::White => ManaTest::color(Color::W),
            Mana::Blue => ManaTest::color(Color::U),
            Mana::Black => ManaTest::color(Color::B),
            Mana::Red => ManaTest::color(Color::R),
            Mana::Green => ManaTest::color(Color::G),
        };
        return Ok(rule(
            FunctioningZone::Battlefield,
            Rule::UnspentMana {
                player: whom(&kept.who)?,
                mana,
                becomes: None,
            },
            None,
        ));
    }
    let (who, action) = restricted_action(value).map_err(|code| gap(&code))?;
    Ok(rule(
        FunctioningZone::Battlefield,
        players_cant(whom(who)?, action),
        None,
    ))
}

/// CR 101.2: the player and action of a "[players] can't [action]" rule,
/// shared by the static rule and the resolving install
/// (`Verb::InstallRule`), which each lower the player and reject with
/// their own prefix.
pub(in crate::rules) fn restricted_action(
    value: &ast::PlayerRule,
) -> Result<(&ast::PlayerRef, Deed), String> {
    use ast::PlayerRule as R;
    Ok(match value {
        R::Variant1(x) => (
            &x.who,
            match x.rule {
                ast::PlayerRuleVariant1Rule::CantGainLife => Deed::GainLife,
                ast::PlayerRuleVariant1Rule::CantLoseLife => Deed::LoseLife,
            },
        ),
        R::Variant2(x) if x.rule == ast::PlayerRuleVariant2Rule::CantDrawCards => {
            (&x.who, Deed::Draw { after: 0 })
        }
        R::DrawLimit(x) => {
            let ast::PlayerRuleDrawLimit {
                who,
                maximum,
                period: ast::LitTurn::Turn,
            } = &**x;
            (
                who,
                Deed::Draw {
                    after: at_most(maximum).ok_or("player-rule:draw-limit")?,
                },
            )
        }
        // Cycling is an activation ban on a keyword class, by player.
        R::Variant2(x) => return Err(format!("player-rule:{}", x.rule.as_str())),
        R::Variant4(x) => (
            &x.who,
            match x.rule {
                ast::PlayerRuleVariant4Rule::CantWinGame => Deed::WinGame,
                ast::PlayerRuleVariant4Rule::CantLoseGame => Deed::LoseGame,
            },
        ),
        _ => return Err(format!("player-rule:{}", variant(value))),
    })
}

/// CR 101.2, 601.3: the player and action of "[players] can't cast
/// [spells]", shared by the static rule and the resolving install, which
/// each lower the player and its window and reject with their own prefix.
/// The spell filter is one [`kir::Pred::matches_characteristics`] reads (face-fixed
/// values, CR 601.2a). "Can't play lands" is the same rule for lands.
pub(in crate::rules) fn cast_prohibition(
    x: &ast::GameProhibitionVariant0,
) -> Result<(&ast::PlayerRef, Deed), String> {
    let from = (x.from.as_deref())
        .map(|from| played_from(from, &x.who))
        .transpose()?;
    let ast::ObjectRef::Each(each) = &*x.what else {
        return Err(format!("prohibit:cast:spells:{}", variant(&*x.what)));
    };
    let action = match x.prohibition {
        ast::CardPlayInstructionAction::Cast => Deed::Cast {
            spells: banned_spells(&each.filter)?,
            from,
            after: 0,
        },
        // CR 305.9: "lands" is every card that can be played but not cast.
        ast::CardPlayInstructionAction::Play
            if crate::operands::present_fields(&each.filter) == ["types"]
                && each.filter.types.as_deref() == Some(&["land".to_owned()]) =>
        {
            Deed::PlayLand { from }
        }
        ast::CardPlayInstructionAction::Play => return Err("prohibit:play".into()),
    };
    Ok((&x.who, action))
}

/// CR 601.3: "from graveyards", "from your hand", "from anywhere other than
/// their hands".
fn played_from(
    from: &ast::ProhibitionSource,
    who: &ast::PlayerRef,
) -> Result<kir::PlayedFrom, String> {
    use HistoryZone as H;
    use ast::ProhibitionSourceZonesItemOwner as Owner;
    let you = matches!(who, ast::PlayerRef::You(_));
    let own = |owner: &Owner| match owner {
        Owner::Your => you,
        _ => *owner == Owner::ActingPlayer,
    };
    let zones = (from.zones.iter())
        .map(|at| match (at.zone, at.owner.as_deref()) {
            _ if at.position.is_some() || at.depth.is_some() => Err("prohibit:from:part"),
            (ast::Zone::Hand, Some(owner)) if own(owner) => Ok(H::OwnHand),
            (ast::Zone::Graveyard, Some(owner)) if own(owner) => Ok(H::OwnGraveyard),
            (ast::Zone::Hand, None | Some(Owner::Any)) => Ok(H::Hand),
            (ast::Zone::Graveyard, None | Some(Owner::Any)) => Ok(H::Graveyard),
            (ast::Zone::Library, None | Some(Owner::Any)) => Ok(H::Library),
            (ast::Zone::Exile, None) => Ok(H::Exile),
            (ast::Zone::Command, None) => Ok(H::Command),
            _ => Err("prohibit:from"),
        })
        .collect::<Result<_, _>>()?;
    Ok(kir::PlayedFrom {
        zones,
        elsewhere: from.relation == ast::ProhibitionSourceRelation::Outside,
    })
}

/// The spells a cast prohibition describes.
fn banned_spells(filter: &ast::ObjectFilter) -> Result<Pred, String> {
    if filter.cls != Some(ast::ObjectFilterCls::Spell) {
        return Err("prohibit:cast:spells:class".into());
    }
    let spells = Printed::rule()
        .describe(filter, Thing::Spell)
        .map_err(|e| format!("prohibit:cast:spells:{}", e.reason))?;
    if !spells.told_card() {
        return Err("player_restriction:cast:spell_filter".into());
    }
    Ok(spells)
}

/// "More than [N] ... each turn".
fn at_most(maximum: &ast::Amount) -> Option<u8> {
    match maximum {
        ast::Amount::Fixed(n) => u8::try_from(n.value).ok().filter(|n| *n > 0),
        _ => None,
    }
}

/// CR 101.2, 601.2i, 611.3: "[players] can't cast more than [N] [spells] each
/// turn".
pub(super) fn cast_limit(limit: &ast::CastLimit) -> Result<StaticAbility, Failure> {
    let ast::CastLimit {
        who,
        what,
        maximum,
        period: ast::LitTurn::Turn,
        count: ast::LitEachPlayerAllCasts::EachPlayerAllCasts,
    } = limit;
    let after = at_most(maximum).ok_or_else(|| gap("cast-limit:maximum"))?;
    let spells = banned_spells(what).map_err(|code| gap(&code))?;
    Ok(rule(
        FunctioningZone::Battlefield,
        players_cant(
            whom(who)?,
            Deed::Cast {
                spells,
                from: None,
                after,
            },
        ),
        None,
    ))
}

/// CR 101.2, 500.1, 604.1: "[players] can't cast [spells] [during your
/// turn]": a player rule whose window is its static condition. Any other
/// window ("during combat", "next turn", a card's first turns) rejects
/// by name.
fn cast_prohibition_rule(x: &ast::GameProhibitionVariant0) -> Result<StaticAbility, Failure> {
    let (who, action) = cast_prohibition(x).map_err(|code| gap(&code))?;
    Ok(rule(
        FunctioningZone::Battlefield,
        players_cant(whom(who)?, action),
        window(x.when.as_deref())?,
    ))
}

/// CR 614.17d: "[cards] in [zones] can't enter the battlefield": what the
/// permanents would be, and where they would come from.
fn entrants(filter: &ast::ObjectFilter) -> Result<(Pred, Vec<HistoryZone>), Failure> {
    let refused = || gap("prohibit:enter:cards");
    let mut said = filter.clone();
    let zones = match (said.zone.take(), said.any_of.take()) {
        (Some(zone), None) => vec![zone],
        (None, Some(arms)) => (arms.into_iter())
            .map(|mut arm| {
                let zone = arm.zone.take().ok_or_else(refused)?;
                present_fields(&arm)
                    .is_empty()
                    .then_some(zone)
                    .ok_or_else(refused)
            })
            .collect::<Result<_, _>>()?,
        _ => return Err(refused()),
    };
    let from = (zones.iter())
        .map(|at| {
            match (
                at.zone,
                crate::compose::condition::is_zone(at, at.zone, false),
            ) {
                (ast::Zone::Graveyard, true) => Ok(HistoryZone::Graveyard),
                (ast::Zone::Library, true) => Ok(HistoryZone::Library),
                _ => Err(refused()),
            }
        })
        .collect::<Result<_, _>>()?;
    if said.cls.take() != Some(ast::ObjectFilterCls::Card) {
        return Err(refused());
    }
    let said = crate::references::copied(filter, said);
    Ok((Printed::rule().describe(&said, Thing::Permanent)?, from))
}

/// CR 115.4, 109.5: "can't be the target of [spells, or abilities from
/// sources]".
pub(in crate::rules) fn targeters(by: &ast::ObjectFilter) -> Result<Vec<Targeter>, Failure> {
    use ast::ObjectFilterCls as Cls;
    let refused = |what: &str| gap(&format!("cant:be-targeted:{what}"));
    // "Spells or abilities from sources": each kind says its own.
    if let (["any_of"], Some(kinds)) = (&present_fields(by)[..], &by.any_of) {
        let each = kinds.iter().map(targeters).collect::<Result<Vec<_>, _>>()?;
        return Ok(each.concat());
    }
    let mut said = by.clone();
    let mut kinds = vec![];
    if let Some(cls) = said.cls.take() {
        kinds.push(cls);
    } else {
        // "Spells or abilities your opponents control".
        let both = said.all_of.take().ok_or_else(|| refused("kind"))?;
        let [both] = both.as_slice() else {
            return Err(refused("kind"));
        };
        for kind in both.any_of.iter().flatten() {
            match (&present_fields(kind)[..], kind.cls) {
                (["cls"], Some(cls)) => kinds.push(cls),
                _ => return Err(refused("kind")),
            }
        }
    }
    let of = control(&mut said).ok_or_else(|| refused("controller"))?;
    let source = said.ability_source.take();
    let said = crate::references::copied(by, said);
    let is = Printed::rule().describe(&said, Thing::Source)?;
    let mut found = vec![];
    for kind in kinds {
        let mut one = Targeter {
            kind: TargeterKind::Spell,
            is: is.clone(),
            of: of.clone(),
            source_of: None,
        };
        match (kind, source.as_deref()) {
            (Cls::Spell, None) => {}
            (Cls::Ability, None) if is.is_empty() => one.kind = TargeterKind::Ability,
            (Cls::Ability, Some(ast::ObjectRef::Each(source))) if is.is_empty() => {
                let mut said = (*source.filter).clone();
                one.kind = TargeterKind::Ability;
                one.source_of = control(&mut said).ok_or_else(|| refused("controller"))?;
                let said = crate::references::copied(&*source.filter, said);
                one.is = Printed::rule().describe(&said, Thing::Source)?;
            }
            _ => return Err(refused("kind")),
        }
        found.push(one);
    }
    let deed = Deed::BeTargeted { by: found.clone() };
    deed.admitted()
        .then_some(found)
        .ok_or_else(|| refused("quality"))
}

/// CR 109.5: whose they are, taken out of the description; `None` for words
/// no rule reads.
fn control(said: &mut ast::ObjectFilter) -> Option<Option<PlayerExpr>> {
    let you = PlayerExpr::static_controller;
    match said.control.take() {
        None => Some(None),
        Some(ast::ObjectFilterControl::You) => Some(Some(you())),
        Some(ast::ObjectFilterControl::Opponent) => Some(Some(PlayerExpr::opponents_of(you()))),
        Some(_) => None,
    }
}

/// CR 500.1, 604.1: a player rule's "during your turn" or "during combat"
/// window, its static condition. Any other window ("next turn", a card's
/// first turns) rejects by name.
fn window(when: Option<&ast::ProhibitionWindow>) -> Result<Option<Cond>, Failure> {
    match when {
        None => Ok(None),
        Some(ast::ProhibitionWindow::Combat(_)) => Ok(Some(Cond::CurrentPhase {
            phase: kir::PhaseKind::Combat,
            ordinal: None,
        })),
        Some(ast::ProhibitionWindow::Turn(turn))
            if matches!(*turn.whose, ast::PlayerRef::You(_)) =>
        {
            Ok(Some(Cond::Among {
                player: PlayerExpr::active(),
                players: PlayerExpr::static_controller(),
            }))
        }
        Some(other) => Err(gap(&format!("prohibit:window:{}", variant(other)))),
    }
}
