//! Immediate mana abilities (CR 106, 605).
//!
//! A mana ability resolves immediately, without the stack and without
//! targets (CR 605.1a, 605.3b). Its production and costs are typed
//! [`ManaAbility`](crate::ManaAbility) fields; the rest of its printed effect
//! is an ordinary program performed after the mana is added.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use crate::{
    CardKind, Definition, HybridPayment, ManaAbility, ManaCost, ManaProduction,
    ManaReplacementCondition,
};

pub(super) struct Mana;

impl VerbDesc for Mana {
    fn operands(&self, walk: &mut Walk<'_, '_>, verb: &Verb) -> Result<(), KirError> {
        let Verb::AddMana {
            player, production, ..
        } = verb
        else {
            foreign(verb)
        };
        walk.player(player)?;
        if let crate::ManaProduction::Repeated { count, .. }
        | crate::ManaProduction::Combination { count, .. }
        | crate::ManaProduction::Choose { amount: count, .. } = production
        {
            walk.amount(count)?;
        }
        Ok(())
    }

    fn audit(
        &self,
        walk: &Walk<'_, '_>,
        verb: &Verb,
        _evaluated: Option<(&'static VerbSignature, Evaluated<'_>)>,
    ) -> Result<Tiers, KirError> {
        let Verb::AddMana {
            player,
            production,
            spend_restriction,
            until,
        } = verb
        else {
            foreign(verb)
        };
        walk.stack_mana_output(player, production, spend_restriction.as_ref(), *until)?;
        Ok(Tiers::EXECUTES)
    }

    fn capabilities(&self, _verb: &Verb, _out: &mut BTreeSet<Capability>) {}
}

/// CR 605.1b: some alternative observes a mana ability's own tap.
fn mana_ability_event(pattern: &EventPattern) -> bool {
    pattern.alternatives().any(|event| match event {
        EventPattern::Grouped { pattern, .. } => mana_ability_event(pattern),
        event => event.taps_for_mana(),
    })
}

/// CR 605.1b, 608.2c: a mana trigger has one output and that output
/// names the player who receives the mana and makes its choices.
pub(crate) fn immediate_trigger_mana_output(
    player: &PlayerExpr,
    production: &ManaProduction,
) -> bool {
    let recipient = player.is_you()
        || matches!(
            player,
            PlayerExpr::Is {
                who: Ref::EventPlayer {
                    role: EventPlayerRole::ActivatingPlayer
                        | EventPlayerRole::ControllerOfEventObject
                }
            }
        );
    recipient
        && (matches!(
            production,
            ManaProduction::AnyColor
                | ManaProduction::EventProducedType {}
                | ManaProduction::SourceChosenColor
        ) || matches!(production, ManaProduction::Fixed { symbols } if !symbols.is_empty()))
}

impl Walk<'_, '_> {
    /// CR 608.2h: a mana ability reads a public count or source counter
    /// balance once. Its departure supplies last-known facts from its
    /// settlement.
    fn mana_count(&self, count: &Amount, a: &ManaAbility) -> Result<(), KirError> {
        if count.as_fixed().is_some() {
            return Ok(());
        }
        let operand = match count {
            Amount::Times { factor, of } if *factor > Quantity::from(1) => of,
            count => count,
        };
        match operand {
            Amount::Count {
                set: SetExpr::Matching { zone, filter },
            } => match zone {
                ZoneExpr::Battlefield | ZoneExpr::Graveyards => Self::audited_filter(zone, filter)?,
                ZoneExpr::Graveyard { of } if *of == PlayerExpr::you(Context::Activated) => {
                    Self::audited_filter(&ZoneExpr::Graveyards, filter)?;
                }
                _ => return unaudited("counted mana zone"),
            },
            // CR 208.3, 608.2h: the greatest stat among permanents, the
            // source's own "other" aside; only a creature has power.
            greatest @ Amount::Greatest { .. }
                if let Some((
                    SetExpr::Matching {
                        zone: zone @ ZoneExpr::Battlefield,
                        filter,
                    },
                    stat,
                )) = greatest.greatest_stat() =>
            {
                if stat != Stat::ManaValue && !filter.only_creatures() {
                    return unaudited("greatest stat of noncreatures");
                }
                return Self::audited_filter(zone, &self.without_source_exclusion(filter)?);
            }
            Amount::CountersOn {
                object: Ref::Source,
                counter: Some(counter),
            } if counter.admitted() => {
                if !a.costs.taps_source()
                    || a.costs.0.len()
                        != 1 + usize::from(
                            a.costs.has_source_object_cost(ChosenCostAction::Sacrifice),
                        )
                    || !a.hybrid_mana.is_empty()
                {
                    return unaudited(
                        "source-counter mana requires an own tap with optional source sacrifice",
                    );
                }
            }
            _ => return unaudited("mana amount"),
        };
        self.audit_verb_amount(count)
    }

    fn stack_mana_output(
        &self,
        player: &PlayerExpr,
        production: &ManaProduction,
        rule: Option<&crate::ManaUnitRule>,
        until: crate::ManaUntil,
    ) -> Result<(), KirError> {
        if self.env.event.is_some_and(|event| event.taps_for_mana()) {
            return if rule.is_none()
                && until.is_step()
                && immediate_trigger_mana_output(player, production)
            {
                Ok(())
            } else {
                unaudited("mana-production:immediate-body")
            };
        }
        // CR 106.4, 608.2c: the controller, or the player of the event.
        if *player != PlayerExpr::you(self.env.context) && !self.supplies_event_player(player) {
            return unaudited("unbound mana recipient");
        }
        // CR 605.1b, 605.5a: only a trigger on a mana ability's activation or
        // resolution is a mana ability (`taps_for_mana`, above); one on any
        // other event uses the stack, even when a mana ability caused it.
        if self.env.context == Context::Triggered && self.env.event.is_none_or(mana_ability_event) {
            return unaudited("trigger mana origin");
        }
        if let Some(rule) = rule
            && (!rule.valid_production()
                || rule.reads_creature_type_choice()
                || matches!(&rule.on_spend, Some(crate::ManaSpendEffect::Trigger { .. })))
        {
            return unaudited("unbound mana unit rule");
        }
        // CR 605.5a, 608.2d, 608.2h: the amount is read and the colors chosen
        // while the spell or ability resolves.
        match production {
            production if !mana_production_supported(production) => {
                unaudited("unbound mana production choice")
            }
            ManaProduction::Fixed { .. } | ManaProduction::AnyColor => Ok(()),
            ManaProduction::Repeated { count, .. }
            | ManaProduction::Combination { count, .. }
            | ManaProduction::Choose {
                amount: count,
                source_chosen: false,
                ..
            } => self.audit_quantity(count),
            _ => unaudited("unbound mana production choice"),
        }
    }
}

/// CR 605.1a: whether a program that adds mana as an activated, nonloyalty
/// ability resolves is a mana ability: it has no target and moves no card to
/// or from a library. None where a step's cards can't be placed, and
/// `Some(false)` for a program that adds no mana. No cost term names a card
/// in a library, so costs never decide this. A delayed or reflexive
/// trigger's body is that trigger's own effect.
pub fn immediate_mana_program(program: &SpellProgram) -> Option<bool> {
    let (mut adds, mut moves) = (false, Some(false));
    for Instruction::Kernel { node, .. } in &program.instructions {
        visit_verbs(node, &mut |verb| {
            adds |= matches!(verb, Verb::AddMana { .. });
            moves = match (moves, moves_library_card(verb)) {
                (Some(true), _) | (_, Some(true)) => Some(true),
                (None, _) | (_, None) => None,
                _ => Some(false),
            };
        });
    }
    if !adds || !program.targets.is_empty() {
        return Some(false);
    }
    moves.map(|moves| !moves)
}

/// CR 605.1a, 401: whether a set's members are cards in a library.
fn in_library(what: &SetExpr) -> Option<bool> {
    match what {
        SetExpr::Matching { zone, .. } => match zone {
            ZoneExpr::Library { .. } => Some(true),
            ZoneExpr::Anywhere | ZoneExpr::NotBattlefield => None,
            ZoneExpr::Battlefield
            | ZoneExpr::Graveyards
            | ZoneExpr::Graveyard { .. }
            | ZoneExpr::Hand { .. }
            | ZoneExpr::Exile
            | ZoneExpr::Stack => Some(false),
        },
        SetExpr::One {
            object: Ref::Source,
        }
        | SetExpr::LinkedExile { .. }
        | SetExpr::TappedFor { .. }
        | SetExpr::DamageSources { .. }
        | SetExpr::LiveResult { .. } => Some(false),
        SetExpr::Union { parts } => {
            (parts.iter().map(in_library)).try_fold(false, |any, part| part.map(|part| any || part))
        }
        SetExpr::One { .. }
        | SetExpr::Pool { .. }
        | SetExpr::Targets { .. }
        | SetExpr::EventMembers { .. }
        | SetExpr::Captured {}
        | SetExpr::Revealed { .. }
        | SetExpr::Result { .. } => None,
    }
}

fn moves_library_card(verb: &Verb) -> Option<bool> {
    let to_library = |to: &Destination| match to {
        Destination::OwnerLibraryTop
        | Destination::OwnerLibraryBottom
        | Destination::OwnerLibraryNth { .. }
        | Destination::OwnerLibraryBottomRandom
        | Destination::OwnerLibraryShuffled => true,
        Destination::Exile { .. }
        | Destination::ExileUntilSourceLeaves
        | Destination::ExileLinkedToSource { .. }
        | Destination::OwnerHand
        | Destination::OneTappedRestOwnerHand
        | Destination::OwnerGraveyard
        | Destination::Battlefield { .. }
        | Destination::BattlefieldWithEffects { .. } => false,
    };
    match verb {
        Verb::Draw { .. } | Verb::Mill { .. } | Verb::ExileLibraryTop { .. } => Some(true),
        Verb::PartitionLibraryTop { destination, .. } => {
            Some(*destination == LibraryPartitionDestination::Graveyard)
        }
        Verb::Search { search, .. } => Some(search.from.is_library() || to_library(&search.to)),
        Verb::Move { to, .. } if to_library(to) => Some(true),
        Verb::Move { what, .. } | Verb::Play { what, .. } => in_library(what),
        Verb::CopyStackObject { .. }
        | Verb::RetargetStackObject { .. }
        | Verb::ReturnFromLinkedExile
        | Verb::SetDesignation { .. }
        | Verb::GainLife { .. }
        | Verb::LoseLife { .. }
        | Verb::SetLife { .. }
        | Verb::ExchangeLife { .. }
        | Verb::GameResult { .. }
        | Verb::CreateEmblem { .. }
        | Verb::AddPhases { .. }
        | Verb::AddTurns { .. }
        | Verb::Skip { .. }
        | Verb::EndTurn {}
        | Verb::SetDayNight { .. }
        | Verb::Fight { .. }
        | Verb::Damage { .. }
        | Verb::Destroy { .. }
        | Verb::Tap { .. }
        | Verb::Untap { .. }
        | Verb::PhaseOut { .. }
        | Verb::ExchangeControl { .. }
        | Verb::ClearStatus { .. }
        | Verb::GiveCounters { .. }
        | Verb::RemovePlayerCounters { .. }
        | Verb::PutCounters { .. }
        | Verb::AddExistingCounters { .. }
        | Verb::SetClassLevel { .. }
        | Verb::DesignateObjects { .. }
        | Verb::TransferCounters { .. }
        | Verb::RemoveCounters { .. }
        | Verb::CreateTokens { .. }
        | Verb::GrantPlay { .. }
        | Verb::CopyCard { .. }
        | Verb::Discard { .. }
        | Verb::Sacrifice { .. }
        | Verb::AddMana { .. }
        | Verb::Counter { .. }
        | Verb::AdditionalLandPlays { .. }
        | Verb::Attach { .. }
        | Verb::Continuous(_)
        | Verb::SetCombatRules { .. }
        | Verb::InstallReplacement { .. }
        | Verb::InstallRule { .. }
        | Verb::ChangeFace { .. }
        | Verb::Shuffle { .. } => Some(false),
    }
}

/// CR 605.3b: what a mana ability may do after adding its mana, on top of
/// the ordinary check of its program. It resolves while a spell or ability is
/// being paid for, so nothing here casts a spell or ends the turn.
fn mana_steps(a: &ManaAbility) -> Result<(), &'static str> {
    let Some(program) = &a.then else {
        return Ok(());
    };
    let mut refused = None;
    for node in a.steps() {
        visit_verbs(node, &mut |verb| {
            refused = refused.or(match verb {
                Verb::AddMana { .. } => Some("adds_mana"),
                Verb::Play { .. } | Verb::EndTurn {} => Some("casts_or_ends_turn"),
                _ if moves_library_card(verb) != Some(false) => Some("library"),
                _ => None,
            });
        });
    }
    match refused {
        Some(refused) => Err(refused),
        None if program.instructions.is_empty() => Err("empty"),
        None if !program.targets.is_empty() => Err("target"),
        None => Ok(()),
    }
}

pub(crate) fn mana_production_supported(production: &ManaProduction) -> bool {
    let distinct = |colors: &[Color]| {
        colors
            .iter()
            .enumerate()
            .all(|(i, c)| !colors[..i].contains(c))
    };
    match production {
        ManaProduction::EachColorAmong { set } => matches!(
            set,
            SetExpr::Matching {
                zone: ZoneExpr::Battlefield,
                ..
            }
        ),
        ManaProduction::Fixed { symbols } => !symbols.is_empty(),
        ManaProduction::Repeated { symbols, .. } => !symbols.is_empty(),
        ManaProduction::Bundles { options } => {
            (2..=crate::MAX_MANA_BUNDLES).contains(&options.len())
                && options.iter().enumerate().all(|(i, bundle)| {
                    (1..=5).contains(&bundle.len())
                        && bundle.windows(2).all(|pair| pair[0] <= pair[1])
                        && !options[..i].contains(bundle)
                })
        }
        // CR 106.1a: two or more distinct listed colors, never colorless.
        ManaProduction::Combination { colors, count } => {
            colors.len() >= 2
                && distinct(colors)
                && !colors.contains(&Color::C)
                && count
                    .as_fixed()
                    .is_none_or(|count| *count >= Quantity::from(1))
        }
        ManaProduction::AnyColor
        | ManaProduction::SourceChosenColor
        | ManaProduction::CommanderColor
        | ManaProduction::ChooseDevotion {}
        | ManaProduction::LandsCouldProduce { .. } => true,
        ManaProduction::Choose {
            colors,
            amount,
            source_chosen: false,
        } => {
            colors.len() >= 2
                && distinct(colors)
                && amount
                    .as_fixed()
                    .is_none_or(|amount| *amount >= Quantity::from(1))
        }
        // CR 105.1, 607.2d: the printed options and one chosen color, which
        // is never colorless.
        ManaProduction::Choose {
            colors,
            amount,
            source_chosen: true,
        } => {
            !colors.is_empty()
                && distinct(colors)
                && !colors.contains(&Color::C)
                && amount.as_fixed() == Some(&Quantity::from(1))
        }
        ManaProduction::Instead { .. } | ManaProduction::EventProducedType {} => false,
    }
}

/// CR 118.3, 602.5, 605.1a: the costs an immediate activation can pay. One
/// that costs nothing needs a limit (CR 731.2: it could otherwise go on
/// forever).
pub fn immediate_mana_payment_supported(ability: &ManaAbility) -> bool {
    let costs = &ability.costs;
    let free = ability.hybrid_mana.is_empty()
        && (costs.mana_only())
            .is_some_and(|cost| cost.generic == Quantity::zero() && cost.colored.is_empty());
    costs.validate_terms(FunctioningZone::Battlefield, true)
        && !(costs.energy().is_some() && !ability.hybrid_mana.is_empty())
        // CR 601.2b, 601.2g-h: "{1}, Remove X counters": X is announced, then
        // the fixed mana is paid beside the removal.
        && !(costs.chosen_counter_removal().is_some()
            && (!ability.hybrid_mana.is_empty() || ability.then.is_some()))
        && !(free && ability.limit.is_none())
}

fn mana_cell(detail: impl AsRef<str>) -> Result<(), String> {
    Err(format!("cell:mana:{}", detail.as_ref()))
}

fn production_name(production: &ManaProduction) -> String {
    let debug = format!("{production:?}");
    let mut name = String::new();
    for (index, c) in debug
        .chars()
        .take_while(|c| c.is_alphanumeric())
        .enumerate()
    {
        if index > 0 && c.is_uppercase() {
            name.push('_');
        }
        name.push(c.to_ascii_lowercase());
    }
    name
}

pub(crate) fn check_printed_mana(d: &Definition, a: &ManaAbility) -> Result<(), String> {
    if a.costs.chosen().is_some_and(|c| c.minimum_power.is_some()) {
        return mana_cell("chosen-total-power");
    }
    // CR 113.6, 605.1a: this executor functions on the battlefield.
    if matches!(d.characteristics.kind, CardKind::Instant | CardKind::Sorcery)
        || !immediate_mana_payment_supported(a)
        || a.spend_restriction.as_ref().is_some_and(|r| {
            !r.valid_production()
                || r.reads_creature_type_choice()
                    && !d.static_abilities.iter().any(|a| {
                        matches!(
                            a.effect,
                            StaticEffect::ChooseOnEntry {
                                choice: EntryChoiceSpec::CreatureType
                            }
                        )
                    })
        })
        || !(mana_production_supported(&a.production) || mana_replacement(a))
        || a.production.reads_source_chosen()
            && !d.static_abilities.iter().any(|a| {
                matches!(&a.effect, StaticEffect::ChooseOnEntry { choice } if choice.is_color())
            })
    {
        return mana_cell(production_name(&a.production));
    }
    // CR 608.2h: a chosen color needs the source at restore, and a count
    // must be one a departed source can still answer.
    if a.costs.moves_source()
        && (a.production.reads_source_chosen() || mana_ability_tiers(a).is_err())
    {
        return mana_cell(production_name(&a.production));
    }
    // CR 107.4e, 605.3a: each hybrid symbol names two distinct colors and is
    // announced before the nested payment; a Phyrexian life alternative is
    // not admitted on a mana ability.
    if !a.hybrid_mana.iter().all(|symbol| {
        matches!(symbol.colors, [HybridPayment::Mana(x), HybridPayment::Mana(y)]
            if x != y && x != Color::C && y != Color::C)
    }) || a.costs.mana().is_some_and(|m| {
        *m == ManaCost {
            generic: Quantity::zero(),
            colored: vec![],
        }
    }) && !a.hybrid_mana.is_empty()
    {
        return mana_cell("hybrid");
    }
    if let Err(refused) = mana_steps(a) {
        return mana_cell(format!("then:{refused}"));
    }
    if a.limit == Some(crate::Limit::EachTurn { times: 0 })
        || !a.window.as_ref().is_none_or(crate::PlayWindow::admitted)
        || a.window.is_some() && a.timing == Some(crate::SpellTiming::MainPhase)
    {
        return mana_cell("restriction");
    }
    // A mana cost would pay nested mana after the condition was read; no
    // admitted conditioned mana ability needs that order.
    if a.condition.as_ref().is_some_and(|c| {
        check_cond(CondSite::Activation { source: true }, c).is_err()
            || a.costs.mana().is_some()
            || !a.hybrid_mana.is_empty()
    }) {
        return mana_cell("condition");
    }
    Ok(())
}

/// Check the production, then qualify the activation executor.
/// Only the single-color and fixed-bundle production paths and their
/// reviewed payment routes have earned the capability's higher tiers.
pub fn mana_ability_tiers(a: &ManaAbility) -> Result<Tiers, KirError> {
    let chosen_counter_removal = a.costs.chosen_counter_removal().is_some();
    if chosen_counter_removal
        && (!a.costs.validate_terms(FunctioningZone::Battlefield, true)
            || !a.hybrid_mana.is_empty()
            || a.production.counter_removal_colors().is_none())
    {
        return unaudited("chosen counter removal mana activation");
    }
    let reviewed_production = match &a.production {
        ManaProduction::EachColorAmong { set } => {
            let SetExpr::Matching {
                zone: ZoneExpr::Battlefield,
                filter,
            } = set
            else {
                return unaudited("mana colors outside battlefield");
            };
            if a.costs.chosen().is_some()
                || super::super::events::any_atom(filter, &|atom| {
                    matches!(
                        atom,
                        Atom::Tapped
                            | Atom::Untapped
                            | Atom::IsNot { .. }
                            | Atom::History { .. }
                            | Atom::ChosenValue { .. }
                    )
                })
            {
                return unaudited("mana colors require a source-independent set");
            }
            // CR 608.2h: audit membership as an immediate count, then
            // read the members' colors instead of their number.
            counted_mana(a, &Amount::Count { set: set.clone() }, false)?;
            false
        }
        ManaProduction::Fixed { .. }
        | ManaProduction::AnyColor
        | ManaProduction::CommanderColor
        | ManaProduction::SourceChosenColor => true,
        // CR 608.2h: a count other than a fixed one is read as the ability
        // resolves, through the audited immediate mana counts.
        ManaProduction::Repeated { symbols, count }
        | ManaProduction::Combination {
            colors: symbols,
            count,
        } => {
            if symbols.is_empty() {
                return unaudited("empty repeated mana bundle");
            }
            counted_mana(a, count, chosen_counter_removal)?;
            false
        }
        ManaProduction::Choose {
            colors,
            amount,
            source_chosen: false,
        } if amount.as_fixed().is_none() && !chosen_counter_removal => {
            if colors.is_empty() {
                return unaudited("empty counted mana choice");
            }
            counted_mana(a, amount, false)?;
            false
        }
        ManaProduction::Instead { original, .. } => {
            if !mana_replacement(a) {
                return unaudited("conditional mana production");
            }
            matches!(original.as_ref(), ManaProduction::Fixed { .. })
        }
        // CR 608.2h: any other counted one-color amount is only the count
        // of this activation's paid counters.
        ManaProduction::Choose { amount, .. }
            if amount.as_fixed().is_none()
                && (!chosen_counter_removal || a.production.counter_removal_colors().is_none()) =>
        {
            return unaudited("counted one-color mana production");
        }
        ManaProduction::ChooseDevotion {}
        | ManaProduction::Choose { .. }
        | ManaProduction::Bundles { .. }
        | ManaProduction::LandsCouldProduce { .. } => false,
        ManaProduction::EventProducedType {} => return unaudited("unbound event mana production"),
    };
    Ok(
        if reviewed_production
            && a.spend_restriction.is_none()
            && a.costs.mana().is_none()
            && a.hybrid_mana.is_empty()
            && a.costs.energy().is_none()
            && a.costs.life().is_none()
            && a.then.is_none()
            && a.window.is_none()
            && a.timing.is_none()
        {
            Tiers::ALL
        } else {
            Tiers::EXECUTES
        },
    )
}

/// Audit an activation's counted amount, read once as it resolves.
fn counted_mana(
    a: &ManaAbility,
    count: &Amount,
    chosen_counter_removal: bool,
) -> Result<(), KirError> {
    let env = Env {
        in_combat: false,
        cast_options: &[],
        given: None,
        linked_type: false,
        aura: false,
        granted: false,
        context: Context::Activated,
        source_zone: FunctioningZone::Battlefield,
        targets: &[],
        event: None,
        announced_x: false,
        divided: false,
        single_cost_object: false,
        exiles_graveyard_source: false,
        chosen_counter_removal,
    };
    let mut walk = Walk::new(&env);
    Walk::amount(&mut walk, count)?;
    if !chosen_counter_removal {
        walk.mana_count(count, a)?;
    }
    Ok(())
}

/// CR 614.15: a tap ability may replace its fixed bundle or its amount of
/// one chosen color. Both branches offer the same kind of announcement.
pub(crate) fn mana_replacement(a: &ManaAbility) -> bool {
    use ManaProduction::{AnyColor, Choose, Fixed, Instead};
    let Instead {
        condition,
        original,
        replacement,
    } = &a.production
    else {
        return false;
    };
    let condition_supported = match condition {
        // "if you control a [filter]", alone or joined: "an Urza's Mine and
        // an Urza's Power-Plant" (CR 205.3i).
        ManaReplacementCondition::Controlled { condition } => {
            check_cond(CondSite::Activation { source: true }, condition).is_ok()
                && controlled(condition)
        }
        ManaReplacementCondition::LandPlayedThisTurn => true,
    };
    let colors = |p: &ManaProduction| match p {
        AnyColor => Some(vec![
            crate::Color::W,
            crate::Color::U,
            crate::Color::B,
            crate::Color::R,
            crate::Color::G,
        ]),
        // A counted amount inside a replacement is not audited.
        Choose { colors, amount, .. } if amount.as_fixed().is_some() => Some(colors.clone()),
        _ => None,
    };
    condition_supported
        && a.costs.0.as_slice() == [crate::CostTerm::TapSource]
        && a.hybrid_mana.is_empty()
        && a.condition.is_none()
        && a.limit.is_none()
        && a.window.is_none()
        && a.timing.is_none()
        && a.then.is_none()
        && a.spend_restriction.is_none()
        && mana_production_supported(original)
        && mana_production_supported(replacement)
        && (matches!(
            (original.as_ref(), replacement.as_ref()),
            (Fixed { .. }, Fixed { .. })
        ) || colors(original).is_some_and(|first| colors(replacement) == Some(first)))
}

/// Each leaf counts battlefield permanents by control, type, subtype or
/// power, the facts the mana policy predicts (CR 205.3i), or asks whether
/// a card is exiled linked to the source (CR 607.2a).
fn controlled(condition: &Cond) -> bool {
    match condition {
        Cond::Not { condition } => controlled(condition),
        Cond::All { conditions } => conditions.iter().all(controlled),
        Cond::Exists {
            set: SetExpr::LinkedExile { filter },
        } => filter.is_empty(),
        Cond::Exists {
            set:
                SetExpr::Matching {
                    zone: ZoneExpr::Battlefield,
                    filter,
                },
        }
        | Cond::Compare {
            left:
                Amount::Count {
                    set:
                        SetExpr::Matching {
                            zone: ZoneExpr::Battlefield,
                            filter,
                        },
                },
            right: Amount::Fixed { .. },
            ..
        } => filter.0.iter().all(|atom| {
            matches!(
                atom,
                Atom::ControlledBy { .. }
                    | Atom::Type { .. }
                    | Atom::Subtype { .. }
                    | Atom::Power { .. }
            )
        }),
        _ => false,
    }
}
