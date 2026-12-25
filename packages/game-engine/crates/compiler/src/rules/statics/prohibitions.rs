//! Game prohibitions, player rules and additional triggers (CR 101.2, 602.5, 603.2d).
use super::*;

/// CR 101.2: a static "can't". A window ("during ...") is read only by the
/// player rules (cast and activate); every other prohibition with one
/// rejects by name.
pub(super) fn game_prohibition(x: &ast::GameProhibition) -> Result<StaticAbility, Failure> {
    Ok(match x {
        ast::GameProhibition::PreventDamage(x) if x.when.is_none() => rule(
            FunctioningZone::Battlefield,
            StaticRule::DamageCantBePrevented {
                event: damage_event(x.kind, x.by.as_deref(), x.to.as_deref(), None)?,
            },
            None,
        ),
        // CR 602.5: a ban that names who can't activate restricts players.
        ast::GameProhibition::Activate(x) if x.who.is_some() => {
            let (who, action) = activate_prohibition(x).map_err(|code| gap(&code))?;
            rule(
                FunctioningZone::Battlefield,
                StaticRule::PlayerRestriction(PlayerRestriction {
                    player: player(who)?,
                    action,
                }),
                your_turn_window(x.when.as_deref())?,
            )
        }
        // CR 602.5: sources known by name alone are in any zone, so the ban
        // is one on every player.
        ast::GameProhibition::Activate(x) if x.when.is_none() && banned_by_name(x) => {
            let action = banned_activation(x).map_err(|code| gap(&code))?;
            rule(
                FunctioningZone::Battlefield,
                StaticRule::PlayerRestriction(PlayerRestriction {
                    player: PlayerExpr::EachPlayer,
                    action,
                }),
                None,
            )
        }
        ast::GameProhibition::Activate(x) => rule(
            FunctioningZone::Battlefield,
            StaticRule::ActivationProhibition(activation_prohibition(x)?),
            None,
        ),
        ast::GameProhibition::Variant0(x) => cast_prohibition_rule(x)?,
        _ => return Err(gap("prohibit")),
    })
}

/// CR 602.5, 605.1a, 109.2: "Activated abilities of [permanents] can't be
/// activated [unless they're mana abilities]." The rule restricts objects;
/// a ban that names who can't activate is a player rule
/// ([`activate_prohibition`]). A window without a player rejects by name.
fn activation_prohibition(
    x: &ast::GameProhibitionActivate,
) -> Result<ActivationProhibition<Scope>, Failure> {
    if x.when.is_some() {
        return Err(gap("prohibit:activate:window"));
    }
    let (abilities, source) = banned_abilities(x).map_err(|code| gap(&code))?;
    let source = source.ok_or_else(|| gap("prohibit:activate:unsourced"))?;
    Ok(ActivationProhibition {
        affects: scope(source, false)?,
        abilities,
    })
}

/// CR 602.5, 605.1a: the activated abilities a printed ban names, and the
/// description of their source if it prints one. The loyalty and {T}-cost
/// qualifiers and "only mana abilities" reject by name.
fn banned_abilities(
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
) -> Result<(&ast::PlayerRef, PlayerAction), String> {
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

fn banned_activation(x: &ast::GameProhibitionActivate) -> Result<PlayerAction, String> {
    let (abilities, source) = banned_abilities(x)?;
    let sources = match source {
        None => None,
        Some(ast::ObjectRef::Each(each)) if each.filter.cls.is_none() || by_name(&each.filter) => {
            let filter = ast::ObjectFilter {
                cls: None,
                ..(*each.filter).clone()
            };
            let filter = lower_static_filter(&filter)
                .map_err(|e| format!("prohibit:activate:sources:{}", e.reason))?;
            if !filter.told_card() {
                return Err("player_restriction:activate:sources".into());
            }
            Some(filter)
        }
        Some(other) => return Err(format!("prohibit:activate:sources:{}", variant(other))),
    };
    Ok(PlayerAction::Activate { abilities, sources })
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
        StaticRule::AdditionalTriggers {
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
        StaticRule::NoTriggers { cause, affects },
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
        StaticRule::PlayerKeywords {
            player: player(&value.who)?,
            keywords,
        },
        None,
    ))
}

/// CR 101.2: a rule about what players can or can't do. "Can't" rules
/// lower to one `PlayerRestriction` per printed clause; the parser gives
/// "Your life total can't change" as its two clauses (CR 119.7, 119.8).
pub(super) fn player_rule(value: &ast::PlayerRule) -> Result<StaticAbility, Failure> {
    if let ast::PlayerRule::MaximumHandSize(x) = value {
        return Ok(rule(
            FunctioningZone::Battlefield,
            StaticRule::MaximumHandSize {
                player: player(&x.who)?,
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
            StaticRule::UnspentMana {
                player: player(&kept.who)?,
                mana,
                becomes: None,
            },
            None,
        ));
    }
    let (who, action) = restricted_action(value).map_err(|code| gap(&code))?;
    Ok(rule(
        FunctioningZone::Battlefield,
        StaticRule::PlayerRestriction(PlayerRestriction {
            player: player(who)?,
            action,
        }),
        None,
    ))
}

/// CR 101.2: the player and action of a "[players] can't [action]" rule,
/// shared by the static rule and the resolving install
/// (`Verb::InstallRule`), which each lower the player and reject with
/// their own prefix.
pub(in crate::rules) fn restricted_action(
    value: &ast::PlayerRule,
) -> Result<(&ast::PlayerRef, PlayerAction), String> {
    use ast::PlayerRule as R;
    Ok(match value {
        R::Variant1(x) => (
            &x.who,
            match x.rule {
                ast::PlayerRuleVariant1Rule::CantGainLife => PlayerAction::GainLife,
                ast::PlayerRuleVariant1Rule::CantLoseLife => PlayerAction::LoseLife,
            },
        ),
        // Draw and search bans wait for two producers that lower whole;
        // cycling is an activation ban on a keyword class, by player.
        R::Variant2(x) => return Err(format!("player-rule:{}", x.rule.as_str())),
        R::Variant4(x) => (
            &x.who,
            match x.rule {
                ast::PlayerRuleVariant4Rule::CantWinGame => PlayerAction::WinGame,
                ast::PlayerRuleVariant4Rule::CantLoseGame => PlayerAction::LoseGame,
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
) -> Result<(&ast::PlayerRef, PlayerAction), String> {
    let from = (x.from.as_deref())
        .map(|from| played_from(from, &x.who))
        .transpose()?;
    let ast::ObjectRef::Each(each) = &*x.what else {
        return Err(format!("prohibit:cast:spells:{}", variant(&*x.what)));
    };
    let action = match x.prohibition {
        ast::CardPlayInstructionAction::Cast => PlayerAction::Cast {
            spells: banned_spells(&each.filter)?,
            from,
            after: 0,
        },
        // CR 305.9: "lands" is every card that can be played but not cast.
        ast::CardPlayInstructionAction::Play
            if crate::operands::present_fields(&each.filter) == ["types"]
                && each.filter.types.as_deref() == Some(&["land".to_owned()]) =>
        {
            PlayerAction::PlayLand { from }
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
    let mut filter = filter.clone();
    filter.cls = None;
    let spells =
        lower_static_filter(&filter).map_err(|e| format!("prohibit:cast:spells:{}", e.reason))?;
    if !spells.told_card() {
        return Err("player_restriction:cast:spell_filter".into());
    }
    Ok(spells)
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
    let after = match &**maximum {
        ast::Amount::Fixed(n) => u8::try_from(n.value).ok().filter(|n| *n > 0),
        _ => None,
    };
    let after = after.ok_or_else(|| gap("cast-limit:maximum"))?;
    let spells = banned_spells(what).map_err(|code| gap(&code))?;
    Ok(rule(
        FunctioningZone::Battlefield,
        StaticRule::PlayerRestriction(PlayerRestriction {
            player: player(who)?,
            action: PlayerAction::Cast {
                spells,
                from: None,
                after,
            },
        }),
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
        StaticRule::PlayerRestriction(PlayerRestriction {
            player: player(who)?,
            action,
        }),
        your_turn_window(x.when.as_deref())?,
    ))
}

/// CR 500.1, 604.1: a player rule's "during your turn" window, its static
/// condition. Any other window ("during combat", "next turn", a card's
/// first turns) rejects by name.
fn your_turn_window(when: Option<&ast::ProhibitionWindow>) -> Result<Option<Cond>, Failure> {
    match when {
        None => Ok(None),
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
