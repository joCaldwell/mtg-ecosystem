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

/// CR 611.2a, 514.2: "this turn". Other durations reject by name.
fn until(effect: &str, duration: &Option<Box<ast::Duration>>) -> Result<Until, Failure> {
    match required(effect, duration)? {
        ast::Duration::EndOfTurn(_) | ast::Duration::ThisTurn(_) => Ok(Until::EndOfTurn),
        other => Err(operand("duration", variant(other))),
    }
}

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
    let until = match continuous::until(cx, Some(duration), None) {
        Some(u @ (Until::EndOfTurn | Until::ControllerNextTurn | Until::Indefinite)) => u,
        _ => return Err(operand("duration", variant(duration))),
    };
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
    Ok(cx.act(Verb::InstallRule { rule, until }))
}

/// CR 502.3, 611.2a-b: "[that permanent] doesn't untap during its
/// controller's next untap step", or "... untap step for as long as [bound]".
/// Bind each legal target or the trigger event's object at installation
/// (CR 400.7, 608.2b).
pub(super) fn untap_skip(
    cx: &mut StepCx<'_>,
    e: &ast::EffectUntapStepSuppression,
) -> Result<Instruction, Failure> {
    const NAME: &str = "untap-step-suppression";
    if !matches!(
        *e.step.owner,
        ast::UntapStepWindowOwner::EachAffectedObjectsController
    ) {
        return Err(step(NAME, "owner"));
    }
    let affects = if let Some(set) = referent::target_group(cx, &e.what)? {
        set
    } else {
        let object = match &*e.what {
            ast::ObjectRef::It(_) | ast::ObjectRef::That(_) => referent::permanent(cx, &e.what)?,
            ast::ObjectRef::Target(_) => Ref::Target {
                slot: printed_target(cx, &e.what, TargetRequirement::Permanent)?,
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
        rule: InstallableRule::UntapSkip { affects, next },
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
    let duration = required("prohibit", &e.duration)?;
    let until = match continuous::until(cx, Some(duration), None) {
        Some(u @ (Until::EndOfTurn | Until::EndOfControllerNextTurn)) => u,
        _ => return Err(operand("duration", variant(duration))),
    };
    let rule = match &*e.prohibition {
        ast::GameProhibition::PreventDamage(x) => {
            if x.when.is_some() || x.by.is_some() || x.to.is_some() {
                return Err(step("prohibit", "prevent-damage:qualified"));
            }
            InstallableRule::DamageCantBePrevented {
                event: DamageEvent {
                    kind: prevention::damage_kind(x.kind),
                    by: None,
                    to: None,
                    involving: None,
                },
            }
        }
        // CR 101.2, 611.2c: "[players] can't cast spells this turn". The
        // printed duration is the rule's window, so a further "during"
        // window rejects by name; the players are fixed as it is installed.
        ast::GameProhibition::Variant0(x) => {
            let (who, action) = cast_prohibition(x)
                .map_err(|code| step("prohibit", code.trim_start_matches("prohibit:")))?;
            if let Some(window) = &x.when {
                return Err(step("prohibit", &format!("window:{}", variant(&**window))));
            }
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
            if let Some(window) = &x.when {
                return Err(step("prohibit", &format!("window:{}", variant(&**window))));
            }
            let player = pilot_player(cx, who)?;
            if reads_game_state(&player) {
                return Err(step("prohibit", "conditional_players"));
            }
            InstallableRule::Player(PlayerRestriction { player, action })
        }
        other => return Err(step("prohibit", &variant(other))),
    };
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
    let ability = crate::compose::keywords::cast_keyword_trigger(name, true, cx.source_block)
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

/// CR 611.2f, 113.10, 601.2a, 101.2: "the next [spells] [caster] casts
/// this turn has [cast keyword]" or "can't be countered". The rule waits
/// for the first matching spell put on the stack, read from the
/// characteristics it has as it moves there (CR 601.2a), so its filter is
/// characteristics only. One gained cast keyword per instruction; storm
/// only where no permanent spell matches (CR 702.40a). A zone and any
/// other occurrence reject by name.
pub(super) fn modify_spells_cast(
    cx: &mut StepCx<'_>,
    e: &ast::EffectModifySpellsCast,
) -> Result<Instruction, Failure> {
    const S: &str = "modify-spells-cast";
    let until = until(S, &e.duration)?;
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
    let ast::ObjectRef::Each(each) = &*scope.spells else {
        return Err(step(S, "spells"));
    };
    let mut filter = (*each.filter).clone();
    if filter.cls.take() != Some(ast::ObjectFilterCls::Spell) {
        return Err(step(S, "spells"));
    }
    let spells = crate::operands::lower_static_filter(&filter)?;
    let caster = pilot_player(
        cx,
        scope.caster.as_deref().ok_or_else(|| step(S, "caster"))?,
    )?;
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
            let permanent = !crate::rules::statics::instant_or_sorcery(&spells);
            let [gift] = <[_; 1]>::try_from(crate::rules::statics::granted_cast_triggers(
                &m.abilities,
                permanent,
                cx.source_block,
            )?)
            .map_err(|_| step(S, "abilities"))?;
            gift
        }
    };
    Ok(cx.act(Verb::InstallRule {
        rule: InstallableRule::SpellRule(SpellRule {
            caster,
            spells,
            from: None,
            next: true,
            gives,
        }),
        until,
    }))
}

/// The keyword a cast-keyword grant prints.
pub(crate) fn cast_keyword_name(e: &ast::EffectGrantCastKeyword) -> &'static str {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn member(var: u32) -> PlayerExpr {
        PlayerExpr::Is {
            who: Ref::BoundVar { id: var },
        }
    }

    fn where_(condition: kir::Cond) -> PlayerExpr {
        PlayerExpr::Where {
            players: Box::new(PlayerExpr::EachPlayer),
            var: 0,
            condition: Box::new(condition),
        }
    }

    /// CR 611.2c, 608.2h: "each other player" is fixed membership; a set
    /// that tests the game state (here, holding a designation) is not, so
    /// the rule would read it live, which a snapshot at install cannot do.
    #[test]
    fn player_rules_admit_only_sets_no_event_can_grow() {
        let you = PlayerExpr::you(Context::Spell);
        let each_other = where_(kir::Cond::Not {
            condition: Box::new(kir::Cond::Among {
                player: member(0),
                players: you.clone(),
            }),
        });
        let holders = where_(kir::Cond::Designated {
            designation: kir::PlayerDesignation::Monarch,
            players: member(0),
        });
        assert!(!reads_game_state(&you));
        assert!(!reads_game_state(&PlayerExpr::opponents_of(you.clone())));
        assert!(!reads_game_state(&each_other));
        assert!(reads_game_state(&holders));
        assert!(reads_game_state(&PlayerExpr::Union {
            members: vec![you, holders.clone()],
        }));
        assert!(reads_game_state(&PlayerExpr::opponents_of(holders)));
    }
}
