//! CR 611.2a-c: rules a resolving instruction installs for a duration
//! (`Verb::InstallRule`). A player rule's player and action come from the
//! mapping its static form uses (`rules::statics::restricted_action`), so
//! a printed rule means the same thing on a permanent and in a resolving
//! instruction.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use crate::rules::statics::{activate_prohibition, cast_prohibition, restricted_action};
use kir::{
    DamageEvent, HistoryZone, InstallableRule, PlayerRestriction, SpellRule, SpellRuleGift, Until,
};

pub(super) enum PlayerRule<'a> {
    Rule(&'a ast::PlayerRule),
    Grant(&'a ast::EffectPlayerGainAbilities),
}

/// CR 611.2a,c: require an explicit window before reading the fixed set of players.
pub(super) fn player_rule(
    cx: &mut StepCx<'_>,
    duration: &Option<Box<ast::Duration>>,
    printed: PlayerRule<'_>,
) -> Result<Instruction, Failure> {
    use crate::rules::statics::grants::{hand_size, player_grant};
    let duration = required("player-rule", duration)?;
    let until = continuous::until(cx, Some(duration), None)
        .ok_or_else(|| operand("duration", variant(duration)))?;
    let mut players = |who: &ast::PlayerRef| {
        let player = pilot_player(cx, who)?;
        if reads_game_state(&player) {
            return Err(step("player-rule", "conditional_players"));
        }
        Ok(player)
    };
    let rule = match printed {
        PlayerRule::Rule(ast::PlayerRule::MaximumHandSize(x)) => InstallableRule::MaximumHandSize {
            player: players(&x.who)?,
            change: hand_size(x)?,
        },
        PlayerRule::Rule(rule) => {
            let (who, action) =
                restricted_action(rule).map_err(|code| step("player-rule", &code))?;
            InstallableRule::Player(PlayerRestriction {
                player: players(who)?,
                action,
            })
        }
        PlayerRule::Grant(e) => {
            let mut keywords = e
                .abilities
                .iter()
                .map(player_grant)
                .collect::<Result<Vec<_>, _>>()?;
            keywords.sort_unstable();
            keywords.dedup();
            InstallableRule::PlayerKeywords {
                player: players(&e.who)?,
                keywords,
            }
        }
    };
    lasting(cx, rule, until)
}

/// CR 502.3, 611.2a-b: "[that permanent] doesn't untap during its
/// controller's next untap step", or "... untap step for as long as [bound]".
/// Bind each legal target, the trigger event's object or the set an earlier
/// step acted on at installation (CR 400.7, 608.2b-c).
pub(super) fn untap_skip(
    cx: &mut StepCx<'_>,
    e: &ast::EffectUntapStepSuppression,
) -> Result<Instruction, Failure> {
    const NAME: &str = "untap-step-suppression";
    let next = matches!(
        e.step.occurrence,
        ast::EffectCreateDelayedTriggerOccurrence::Next
    ) && e.duration.is_none();
    let yours = match &*e.step.owner {
        ast::UntapStepWindowOwner::EachAffectedObjectsController => false,
        ast::UntapStepWindowOwner::PlayerRef(player)
            if next && matches!(player.as_ref(), ast::PlayerRef::You(_)) =>
        {
            true
        }
        _ => return Err(step(NAME, "owner")),
    };
    let affects = if next
        && cx.context == kir::Context::Activated
        && crate::references::names_source(&e.what)
    {
        SetExpr::One {
            object: Ref::Source,
        }
    } else if let Some(set) = named::live(cx, &e.what)? {
        set
    } else {
        let object = match &*e.what {
            ast::ObjectRef::It(_) | ast::ObjectRef::That(_) => referent::permanent(cx, &e.what)?,
            ast::ObjectRef::Target(_) => Ref::Target {
                slot: printed_target(cx, &e.what, TargetRequirement::Permanent)?,
                member: None,
            },
            other => return Err(operand("untap_skipped", variant(other))),
        };
        if !matches!(object, Ref::Target { .. } | Ref::EventObject { .. }) {
            return Err(operand("untap_skipped", "reference"));
        }
        SetExpr::One { object }
    };
    let (next, until) = match (&e.step.occurrence, e.duration.as_deref()) {
        (ast::EffectCreateDelayedTriggerOccurrence::Next, None) => (true, Until::Indefinite),
        (
            ast::EffectCreateDelayedTriggerOccurrence::Each,
            Some(duration @ ast::Duration::AsLongAs(_)),
        ) => {
            let until = continuous::until(cx, Some(duration), Some(&affects))
                .ok_or_else(|| step("duration", "as_long_as"))?;
            (false, until)
        }
        (_, Some(other)) => return Err(operand("duration", variant(other))),
        (_, None) => return Err(step(NAME, "occurrence")),
    };
    Ok(cx.act(Verb::InstallRule {
        rule: InstallableRule::UntapSkip {
            affects,
            next,
            yours,
        },
        until,
    }))
}

/// CR 611.2c: a resolving effect that changes no object's characteristics
/// or controller modifies the rules, so it is not locked to the players it
/// first affects. The executor reads the players once, as the rule is
/// installed (CR 608.2h). That equals a live read only for a set no game
/// event can grow: one bound by references, every player, opponents, and
/// membership in such sets ("each other player"). A set that tests the game
/// state ("each player who controls a creature") rejects by name.
fn reads_game_state(player: &PlayerExpr) -> bool {
    match player {
        PlayerExpr::Is { .. }
        | PlayerExpr::ControllerOf { .. }
        | PlayerExpr::OwnerOf { .. }
        | PlayerExpr::EachPlayer => false,
        PlayerExpr::OpponentsOf { player } => reads_game_state(player),
        PlayerExpr::Union { members } => members.iter().any(reads_game_state),
        PlayerExpr::Where {
            players, condition, ..
        } => reads_game_state(players) || !membership(condition),
    }
}

/// A (negated) membership test over a set that reads no game state.
fn membership(condition: &kir::Cond) -> bool {
    match condition {
        kir::Cond::Not { condition } => membership(condition),
        kir::Cond::Among { players, .. } => !reads_game_state(players),
        _ => false,
    }
}

/// CR 615.12: "damage can't be prevented this turn"; CR 101.2: "[players]
/// can't cast spells" and "[players] can't activate abilities". The installed
/// rule admits its own cleanup boundary (CR 611.2a, 514.2).
pub(super) fn prohibit(
    cx: &mut StepCx<'_>,
    e: &ast::EffectProhibit,
) -> Result<Instruction, Failure> {
    let when = match &*e.prohibition {
        ast::GameProhibition::Variant0(x) => x.when.as_deref(),
        ast::GameProhibition::Activate(x) => x.when.as_deref(),
        _ => None,
    };
    let until = match (e.duration.as_deref(), when) {
        // CR 611.2a: "[players] can't cast spells during that player's next
        // turn": one effect for each, waiting for a turn of their own.
        (None, Some(ast::ProhibitionWindow::NextTurn(turn))) => {
            let ast::GameProhibition::Variant0(ban) = &*e.prohibition else {
                return Err(step("prohibit", "window:next-turn"));
            };
            if !players::names_each(cx, &ban.who, &turn.whose)? {
                return Err(step("prohibit", "window:next-turn:player"));
            }
            Until::DuringNextTurn
        }
        // The printed duration is the rule's window.
        (Some(_), Some(window)) => {
            return Err(step("prohibit", &format!("window:{}", variant(window))));
        }
        (duration, _) => {
            let duration = duration.ok_or_else(|| step("prohibit", "duration"))?;
            continuous::until(cx, Some(duration), None)
                .ok_or_else(|| operand("duration", variant(duration)))?
        }
    };
    let rule = match &*e.prohibition {
        ast::GameProhibition::PreventDamage(x) => {
            if x.when.is_some() || x.by.is_some() || x.to.is_some() {
                return Err(step("prohibit", "prevent-damage:qualified"));
            }
            InstallableRule::DamageCantBePrevented {
                event: DamageEvent::new(prevention::damage_kind(x.kind)),
            }
        }
        // CR 101.2, 611.2c: "[players] can't cast spells this turn"; the
        // players are fixed as it is installed.
        ast::GameProhibition::Variant0(x) => {
            let (who, action) = cast_prohibition(x)
                .map_err(|code| step("prohibit", code.trim_start_matches("prohibit:")))?;
            let player = pilot_player(cx, who)?;
            if reads_game_state(&player) {
                return Err(step("prohibit", "conditional_players"));
            }
            InstallableRule::Player(PlayerRestriction { player, action })
        }
        // CR 602.5, 611.2c: "[players] can't activate [abilities] this
        // turn". A ban with no player restricts one permanent's abilities
        // (Trickbind, the object rule) and rejects by name below.
        ast::GameProhibition::Activate(x) if x.who.is_some() => {
            let (who, action) = activate_prohibition(x)
                .map_err(|code| step("prohibit", code.trim_start_matches("prohibit:")))?;
            let player = pilot_player(cx, who)?;
            if reads_game_state(&player) {
                return Err(step("prohibit", "conditional_players"));
            }
            InstallableRule::Player(PlayerRestriction { player, action })
        }
        other => return Err(step("prohibit", &variant(other))),
    };
    lasting(cx, rule, until)
}

/// `Until::admits` says which durations an installed rule can have.
fn lasting(cx: &StepCx<'_>, rule: InstallableRule, until: Until) -> Result<Instruction, Failure> {
    if !until.admits(&kir::Lasts::Rule(&rule)) {
        return Err(step("duration", "rule"));
    }
    Ok(cx.act(Verb::InstallRule { rule, until }))
}

/// CR 113.10, 611.2a, 702.85a: "as you cast spells from your hand this
/// turn, they gain cascade". The archive's one form names the caster, the
/// zone, the keyword and the duration literally, so each lowers without a
/// choice; the spells are those cast after the rule is installed.
pub(super) fn grant_cast_keyword(
    cx: &mut StepCx<'_>,
    e: &ast::EffectGrantCastKeyword,
) -> Result<Instruction, Failure> {
    let name = cast_keyword_name(e);
    let ability = crate::compose::keywords::cast_keyword_trigger(name, cx.source_block)
        .ok_or_else(|| step("grant-cast-keyword", &format!("keyword:{name}")))?;
    Ok(cx.act(Verb::InstallRule {
        rule: InstallableRule::SpellRule(SpellRule {
            caster: PlayerExpr::you(cx.context),
            spells: kir::Pred::default(),
            from: Some(HistoryZone::OwnHand),
            next: false,
            gives: SpellRuleGift::Trigger { ability },
        }),
        until: Until::EndOfTurn,
    }))
}

/// CR 601.2a, 611.2a, 611.2f: whose spells a rule for the turn covers and which.
fn covered(
    cx: &mut StepCx<'_>,
    name: &str,
    spells: &ast::ObjectRef,
    caster: Option<&ast::PlayerRef>,
) -> Result<(PlayerExpr, kir::Pred), Failure> {
    let ast::ObjectRef::Each(each) = spells else {
        return Err(step(name, "spells"));
    };
    let mut filter = (*each.filter).clone();
    if filter.cls.take() != Some(ast::ObjectFilterCls::Spell) {
        return Err(step(name, "spells"));
    }
    let spells = crate::operands::lower_static_filter(&filter)?;
    let caster = pilot_player(cx, caster.ok_or_else(|| step(name, "caster"))?)?;
    if reads_game_state(&caster) {
        return Err(step(name, "conditional_players"));
    }
    Ok((caster, spells))
}

/// CR 601.2f, 611.2a: "[the next] [spells] [caster] cast this turn cost
/// {N} less [more] to cast", {X} read once, as the rule is installed
/// (CR 608.2h).
pub(super) fn cost_modification(
    cx: &mut StepCx<'_>,
    e: &ast::EffectCostModification,
) -> Result<Instruction, Failure> {
    use crate::rules::statics::{changed, cost_change, one_generic};
    const S: &str = "cost-modification";
    let duration = required(S, &e.duration)?;
    let until = match continuous::until(cx, Some(duration), None) {
        Some(u @ (Until::EndOfTurn | Until::ControllerNextTurn)) => u,
        _ => return Err(operand("duration", variant(duration))),
    };
    let ast::CostModificationScope::Cast(scope) = &*e.scope else {
        return Err(step(S, "scope"));
    };
    if scope.from.is_some() || scope.not_from.is_some() {
        return Err(step(S, "from"));
    }
    let next = match scope.occurrence.as_deref() {
        None => false,
        Some(ast::CostModificationOccurrence::Next(_)) => true,
        Some(_) => return Err(step(S, "occurrence")),
    };
    let (caster, spells) = covered(cx, S, &scope.spells, scope.caster.as_deref())?;
    let (change, multiplier) = match (e.change.symbols.as_slice(), e.multiplier.as_deref()) {
        ([x], None) if x == "X" => (
            changed(e.change.direction, one_generic()),
            Some(cx.bound_x().unwrap_or_else(kir::Amount::announced_x)),
        ),
        (_, None) => (cost_change(&e.change)?, None),
        (_, Some(_)) => return Err(step(S, "multiplier")),
    };
    let rule = SpellRule {
        caster,
        spells,
        from: None,
        next,
        gives: SpellRuleGift::Cost(kir::CostChange::of(change, multiplier)),
    };
    if !rule.admitted() {
        return Err(step(S, "spells"));
    }
    Ok(cx.act(Verb::InstallRule {
        rule: InstallableRule::SpellRule(rule),
        until,
    }))
}

/// CR 118.9, 601.3b, 611.2a: "you may cast [the next] [spells] [from your hand]
/// this turn [as though they had flash] [without paying their mana costs]",
/// with what else becomes of that spell, each a rule of its own that the same
/// next spell spends. It opens no zone. `None` for any other permission.
pub(super) fn given_to_casts(
    cx: &mut StepCx<'_>,
    permission: &ast::CardPlayInstruction,
    until: Until,
) -> Option<Result<Instruction, Failure>> {
    use crate::rules::{permits, statics};
    let ast::CardPlayInstruction {
        who,
        action: ast::CardPlayInstructionAction::Cast,
        what,
        from,
        from_among: None,
        alternative_cost,
        optional_alternative_cost: None,
        required_if_able: None,
        additional_costs: None,
        spell_abilities: None,
        timing,
        using_keyword: None,
        as_adventure: None,
        occurrence,
        condition: None,
        use_limit: None,
        mana_payment: None,
        riders,
    } = permission
    else {
        return None;
    };
    const S: &str = "play_permission";
    let from = match from.as_deref() {
        None => None,
        Some(from) if statics::own_hand(from) => Some(HistoryZone::OwnHand),
        Some(_) => return None,
    };
    let spells_only = matches!(&**what, ast::ObjectRef::Each(each)
        if each.filter.cls == Some(ast::ObjectFilterCls::Spell));
    if !spells_only || until != Until::EndOfTurn || timing.is_none() && alternative_cost.is_none() {
        return None;
    }
    Some((|| {
        let (caster, spells) = covered(cx, S, what, Some(who))?;
        let flash = timing.map(|_| mtg_contracts::CastTiming::Flash);
        let mut gifts = vec![match alternative_cost.as_deref() {
            None => SpellRuleGift::AsThoughFlash,
            Some(cost) => statics::instead(statics::play_cost(cost)?, None, flash),
        }];
        for rider in riders.iter().flatten() {
            gifts.push(match rider {
                ast::PlayRider::CantBeCountered(_) => SpellRuleGift::CantBeCountered,
                rider => {
                    let then = permits::rider_then(&permits::Place::Lasting(cx), rider, &spells)?;
                    if !then.spell.is_empty() {
                        return Err(step(S, "rider:applies-to"));
                    }
                    SpellRuleGift::Follows { does: then.does }
                }
            });
        }
        let mut rules = vec![];
        for gives in gifts {
            let rule = SpellRule {
                caster: caster.clone(),
                spells: spells.clone(),
                from,
                next: occurrence.is_some(),
                gives,
            };
            if !rule.admitted() {
                return Err(step(S, "spells"));
            }
            rules.push(kir::Node::Do(Verb::InstallRule {
                rule: InstallableRule::SpellRule(rule),
                until: until.clone(),
            }));
        }
        Ok(cx.act_node(match <[kir::Node; 1]>::try_from(rules) {
            Ok([rule]) => rule,
            Err(rules) => kir::Node::Seq(rules),
        }))
    })())
}

/// CR 611.2f, 113.10, 601.2a, 101.2: "the next [spells] [caster] casts
/// this turn has [cast keyword]" or "can't be countered". The rule waits
/// for the first matching spell put on the stack, read from the
/// characteristics it has as it moves there (CR 601.2a), so its filter is
/// characteristics only. One gained cast keyword per instruction. A zone
/// and any other occurrence reject by name.
pub(super) fn modify_spells_cast(
    cx: &mut StepCx<'_>,
    e: &ast::EffectModifySpellsCast,
) -> Result<Instruction, Failure> {
    const S: &str = "modify-spells-cast";
    let duration = required(S, &e.duration)?;
    let until = continuous::until(cx, Some(duration), None)
        .ok_or_else(|| operand("duration", variant(duration)))?;
    let scope = &*e.scope;
    if !matches!(
        scope.occurrence.as_deref(),
        Some(ast::CostModificationOccurrence::Next(_))
    ) {
        return Err(step(S, "occurrence"));
    }
    if scope.from.is_some() || scope.not_from.is_some() {
        return Err(step(S, "from"));
    }
    let (caster, spells) = covered(cx, S, &scope.spells, scope.caster.as_deref())?;
    let [modifier] = e.modifiers.as_slice() else {
        return Err(step(S, "modifiers"));
    };
    use ast::EffectModifySpellsCastModifiersItem as M;
    let qualified = match modifier {
        M::Cant(m) => {
            m.for_each.is_some()
                || m.multiplier.is_some()
                || m.value_scope.is_some()
                || m.condition.is_some()
                || m.condition_scope.is_some()
        }
        M::Abilities(m) => {
            m.for_each.is_some()
                || m.multiplier.is_some()
                || m.value_scope.is_some()
                || m.condition.is_some()
                || m.condition_scope.is_some()
        }
    };
    if qualified {
        return Err(step(S, "modifier:qualified"));
    }
    let gives = match modifier {
        // CR 101.2: "can't be countered".
        M::Cant(m) => match *m.action {
            ast::CantAction::BeCountered => SpellRuleGift::CantBeCountered,
            _ => return Err(step(S, "cant")),
        },
        M::Abilities(m) => {
            let [gift] = <[_; 1]>::try_from(crate::rules::statics::granted_cast_triggers(
                &m.abilities,
                cx.source_block,
            )?)
            .map_err(|_| step(S, "abilities"))?;
            if matches!(gift, SpellRuleGift::Option(_)) {
                return Err(step(S, "abilities"));
            }
            gift
        }
    };
    let rule = SpellRule {
        caster,
        spells,
        from: None,
        next: true,
        gives,
    };
    lasting(cx, InstallableRule::SpellRule(rule), until)
}

/// The keyword a cast-keyword grant prints.
fn cast_keyword_name(e: &ast::EffectGrantCastKeyword) -> &'static str {
    match e.keyword {
        ast::LitCascade::Cascade => "cascade",
    }
}

/// The operands of each "as you cast spells from your hand this turn, they
/// gain cascade" step of a triggered ability, which [`grant_cast_keyword`]
/// reads whole: its caster, zone and "they" are literals of the one form,
/// and "they" names the spells of the same instruction, not an antecedent.
/// The block account and the reference check omit them.
pub(crate) fn cast_keyword_operands(ability: &ast::Ability) -> Vec<String> {
    let ast::Ability::Triggered(ability) = ability else {
        return vec![];
    };
    let mut whole = vec![];
    for (sentence, body) in ability.effects.iter().enumerate() {
        for (index, step) in body.steps.iter().enumerate() {
            if matches!(step, ast::Effect::GrantCastKeyword(_)) {
                for field in ["caster", "from", "what"] {
                    whole.push(format!("/effects/{sentence}/steps/{index}/{field}"));
                }
            }
        }
    }
    whole
}
