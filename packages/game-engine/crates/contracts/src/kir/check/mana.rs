//! Immediate mana abilities (CR 106, 605).
//!
//! A mana ability resolves immediately, without the stack and without
//! targets (CR 605.1a, 605.3b). Its production and costs are typed
//! [`ManaAbility`](crate::ManaAbility) fields; the rest of its printed effect
//! is an ordinary program performed after the mana is added.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use crate::{
    CardKind, Definition, HybridPayment, Instruction, ManaAbility, ManaColors, ManaCost,
    ManaOutput, ManaProduction, ManaSplit,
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
        (production.outputs()).try_for_each(|output| walk.amount(&output.amount))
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

/// CR 605.1b, 605.4a: whether an immediate mana trigger can add this. Its
/// output names the player who gets the mana and makes its choices; what it
/// reads needs no resolving frame.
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
    let counted = |amount: &Amount| match amount {
        Amount::Count {
            set: SetExpr::Matching { zone, filter },
        } => matches!(zone, ZoneExpr::Battlefield) && Walk::audited_filter(zone, filter).is_ok(),
        amount => amount.as_fixed().is_some(),
    };
    recipient
        && production.instead.is_none()
        && mana_production_supported(production)
        && production.outputs().all(|output| {
            counted(&output.amount)
                && matches!(
                    output.colors,
                    ManaColors::Listed { .. }
                        | ManaColors::Produced {}
                        | ManaColors::SourceChosen {}
                )
        })
}

impl Walk<'_, '_> {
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
        let listed = |output: &ManaOutput| output.colors.listed().is_some();
        if !mana_production_supported(production)
            || production.instead.is_some()
            || !production.outputs().all(listed)
        {
            return unaudited("unbound mana production choice");
        }
        (production.outputs()).try_for_each(|output| match output.amount.as_fixed() {
            Some(_) => Ok(()),
            None => self.audit_quantity(&output.amount),
        })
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
        | SetExpr::DamageSources { .. } => Some(false),
        SetExpr::Union { parts } => {
            (parts.iter().map(in_library)).try_fold(false, |any, part| part.map(|part| any || part))
        }
        SetExpr::One { .. }
        | SetExpr::Pool { .. }
        | SetExpr::Targets { .. }
        | SetExpr::EventMembers { .. }
        | SetExpr::Revealed { .. }
        | SetExpr::Past { .. } => None,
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
        | Verb::LoseMana { .. }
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

/// CR 605.3b, 605.4a: what a mana ability may do after adding its mana, on
/// top of the ordinary check of its program. It resolves while a spell or
/// ability is being paid for, so nothing here casts a spell or ends the turn.
pub(crate) fn mana_steps(steps: &[Instruction]) -> Result<(), &'static str> {
    let mut refused = None;
    for Instruction::Kernel { node, .. } in steps {
        visit_verbs(node, &mut |verb| {
            refused = refused.or(match verb {
                Verb::AddMana { .. } => Some("adds_mana"),
                Verb::Play { .. } | Verb::EndTurn {} => Some("casts_or_ends_turn"),
                _ if moves_library_card(verb) != Some(false) => Some("library"),
                _ => None,
            });
        });
    }
    refused.map_or(Ok(()), Err)
}

/// Whether one part of an option has a printed form the rules read.
fn output_supported(output: &ManaOutput) -> bool {
    let listed = output.colors.listed();
    let distinct = |colors: &[Color]| {
        colors.len() >= 2 && (colors.iter().enumerate()).all(|(i, c)| !colors[..i].contains(c))
    };
    let split = |colors: &[Color]| distinct(colors) && !colors.contains(&Color::C);
    let amount = output.amount.as_fixed();
    amount.is_none_or(|amount| *amount >= Quantity::from(1))
        && match output.split {
            ManaSplit::Each => match &output.colors {
                ManaColors::Listed { colors } => !colors.is_empty(),
                colors => matches!(colors, ManaColors::Among { .. }),
            },
            ManaSplit::One => listed.is_none_or(distinct),
            // CR 106.1a: two or more listed colors, never colorless.
            ManaSplit::Combination => listed.is_some_and(split),
            ManaSplit::Different => listed.is_some_and(|colors| {
                split(colors)
                    && amount.is_some_and(|n| {
                        (2.into()..=Quantity::from(colors.len() as i64)).contains(n)
                    })
            }),
        }
}

/// How many ways there are to add one part, none past a listed question or
/// when an amount read later decides it. Colors read later are at most six.
fn output_ways(output: &ManaOutput) -> Option<usize> {
    let colors = output.colors.listed().map_or(6, <[Color]>::len);
    let picks = |among: usize, count: usize| {
        (0..count).try_fold(1_usize, |ways, i| {
            Some(ways.checked_mul(among - i)? / (i + 1))
        })
    };
    let amount = output.amount.as_fixed().and_then(Quantity::to_usize);
    match output.split {
        ManaSplit::Each => Some(1),
        ManaSplit::One => Some(colors),
        ManaSplit::Combination => {
            let amount = amount.filter(|n| *n <= crate::MAX_MANA_BUNDLES)?;
            picks(colors + amount - 1, amount)
        }
        ManaSplit::Different => picks(colors, amount?),
    }
}

/// Whether one branch asks at most one question the seat can be shown: a
/// color, a split of one amount, or a short list of fixed bundles.
fn branch_supported(branch: &ManaProduction) -> bool {
    let options = branch.options.as_slice();
    let distinct = (options.iter().enumerate()).all(|(i, option)| !options[..i].contains(option));
    if !distinct
        || options.is_empty()
        || !(options.iter()).all(|o| !o.is_empty() && o.iter().all(output_supported))
    {
        return false;
    }
    if matches!(options, [option] if option.len() == 1) {
        return true;
    }
    let ways = |option: &Vec<ManaOutput>| {
        (option.iter()).try_fold(1_usize, |ways, part| ways.checked_mul(output_ways(part)?))
    };
    let total = (options.iter()).try_fold(0_usize, |sum, option| sum.checked_add(ways(option)?));
    // A list shows each bundle whole, so it needs its amounts; one way to add
    // the mana, or one color to each way, lists none.
    let fixed = || (options.iter().flatten()).all(|part| part.amount.as_fixed().is_some());
    let color = |option: &Vec<ManaOutput>| match option.as_slice() {
        [part] if part.split == ManaSplit::Each => match part.colors.listed() {
            Some([color]) => Some(*color),
            _ => None,
        },
        _ => None,
    };
    let colors: Vec<_> = options.iter().filter_map(color).collect();
    let apart = colors.len() == options.len()
        && (colors.iter().enumerate()).all(|(i, color)| !colors[..i].contains(color));
    total.is_some_and(|n| n <= crate::MAX_MANA_BUNDLES && (n == 1 || apart || fixed()))
}

pub(crate) fn mana_production_supported(production: &ManaProduction) -> bool {
    production.branches().all(branch_supported)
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
        || !mana_production_supported(&a.production)
        || a.production.reads_source_chosen()
            && !d.static_abilities.iter().any(|a| {
                matches!(&a.effect, StaticEffect::ChooseOnEntry { choice } if choice.is_color())
            })
    {
        return mana_cell("production");
    }
    // CR 608.2h: a chosen color or type needs the source as the mana is made.
    if a.costs.moves_source()
        && (a.production.reads_source_chosen() || a.production.reads_source_type())
        || a.production.reads_source_type()
            && !d.static_abilities.iter().any(|a| {
                matches!(
                    a.effect,
                    StaticEffect::ChooseOnEntry {
                        choice: EntryChoiceSpec::CreatureType
                    }
                )
            })
    {
        return mana_cell("source_choice");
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
    if let Some(then) = &a.then {
        let refused = match (then.instructions.is_empty(), then.targets.is_empty()) {
            (true, _) => Err("empty"),
            (_, false) => Err("target"),
            _ => mana_steps(&then.instructions),
        };
        if let Err(refused) = refused {
            return mana_cell(format!("then:{refused}"));
        }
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

/// Check what the production reads, then qualify the activation executor.
/// Only one mana of a printed or chosen color and fixed bundles, and their
/// reviewed payment routes, have earned the capability's higher tiers.
pub fn mana_ability_tiers(a: &ManaAbility) -> Result<Tiers, KirError> {
    let paid = a.production.paid_output();
    if a.costs.chosen_counter_removal().is_some()
        && (!a.costs.validate_terms(FunctioningZone::Battlefield, true)
            || !a.hybrid_mana.is_empty()
            || !paid.is_some_and(|output| output.colors.listed().is_some())
            || a.production.instead.is_some())
    {
        return unaudited("chosen counter removal mana activation");
    }
    if !mana_production_supported(&a.production) {
        return unaudited("mana production");
    }
    for output in a.production.outputs() {
        activation_amount(a, &output.amount)?;
        match &output.colors {
            ManaColors::Listed { .. } | ManaColors::Commander {} | ManaColors::SourceChosen {} => {}
            ManaColors::Produced {} => return unaudited("unbound event mana production"),
            ManaColors::CouldProduce { lands, .. } => could_produce_lands(lands)?,
            ManaColors::Among { set } => colors_among(a, set)?,
        }
    }
    for condition in a.production.conditions() {
        check_cond(CondSite::Activation { source: true }, condition)?;
    }
    let one = Amount::fixed(1);
    let reviewed = matches!(a.production.options.as_slice(), [option] if matches!(option.as_slice(),
    [output] if output.amount == one && match &output.colors {
        ManaColors::Listed { colors } => {
            output.split == ManaSplit::Each || colors.as_slice() == ManaProduction::COLORS
        }
        colors => matches!(colors, ManaColors::Commander {} | ManaColors::SourceChosen {}),
    }));
    Ok(
        if reviewed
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

/// CR 106.7: only a land's abilities are read for the mana it could produce.
fn could_produce_lands(lands: &SetExpr) -> Result<(), KirError> {
    let land = Atom::Type {
        kind: CardKind::Land,
    };
    match lands {
        SetExpr::Matching {
            zone: ZoneExpr::Battlefield,
            filter,
        } if filter.0.contains(&land) && !super::super::events::any_atom(filter, &on_payment) => {
            activation_reads(&Amount::Count { set: lands.clone() })
        }
        _ => unaudited("mana a set of nonlands could produce"),
    }
}

/// CR 105.2, 608.2h: the colors of permanents, or of cards in "your"
/// graveyard, audited as an immediate count of them.
fn colors_among(a: &ManaAbility, set: &SetExpr) -> Result<(), KirError> {
    let SetExpr::Matching { zone, filter } = set else {
        return unaudited("mana colors outside a zone");
    };
    if a.costs.chosen().is_some() || super::super::events::any_atom(filter, &on_payment) {
        return unaudited("mana colors require a source-independent set");
    }
    match zone {
        ZoneExpr::Battlefield => activation_amount(a, &Amount::Count { set: set.clone() }),
        ZoneExpr::Graveyard { of } if of.is_you() => {
            activation_reads(&Amount::Count { set: set.clone() })
        }
        _ => unaudited("mana colors outside a public zone"),
    }
}

/// What paying for something can change about a permanent beside where it is.
fn on_payment(atom: &Atom) -> bool {
    matches!(
        atom,
        Atom::Tapped
            | Atom::Untapped
            | Atom::IsNot { .. }
            | Atom::History { .. }
            | Atom::ChosenValue { .. }
    )
}

/// CR 608.2h: an amount a mana ability reads once as it adds its mana. What
/// it reads of its source is the source as it is then, or as it last was.
fn activation_amount(a: &ManaAbility, amount: &Amount) -> Result<(), KirError> {
    let changes_source = || {
        a.costs.0.iter().any(|term| {
            matches!(
                term,
                crate::CostTerm::RemoveSourceCounters { .. }
                    | crate::CostTerm::RemoveChosenCounters { .. }
                    | crate::CostTerm::PlaceCounters { .. }
            )
        })
    };
    let own = |ok: bool| {
        if ok && !changes_source() {
            Ok(())
        } else {
            unaudited("mana amount its own cost changes")
        }
    };
    match amount {
        Amount::Fixed { .. } => Ok(()),
        Amount::Times { factor, of } if *factor > Quantity::from(1) => activation_amount(a, of),
        Amount::Sum { terms } if !terms.is_empty() => {
            terms.iter().try_for_each(|term| activation_amount(a, term))
        }
        Amount::Var {
            of:
                Ref::Past {
                    of: Past::Cost,
                    role: StepRole::Amount,
                    ..
                },
        } if a.costs.chosen_counter_removal().is_some() => Ok(()),
        // CR 122.1, 208.1: "its power", "each counter on it".
        Amount::CountersOn {
            object: Ref::Source,
            counter,
        } => own(counter.as_ref().is_none_or(CounterKind::admitted)),
        Amount::StatOf {
            object: Ref::Source,
            stat: Stat::Power | Stat::Toughness,
        }
        | Amount::SignedStatOf {
            object: Ref::Source,
            stat: Stat::Power | Stat::Toughness,
        } => own(true),
        // CR 700.5.
        Amount::Devotion { player, colors }
            if player.is_you() && !colors.is_empty() && !colors.contains(&Color::C) =>
        {
            Ok(())
        }
        // CR 208.3: only a creature has power.
        Amount::Distinct {
            set:
                SetExpr::Matching {
                    zone: ZoneExpr::Battlefield,
                    filter,
                },
            characteristic: DistinctCharacteristic::Power,
        } if filter.only_creatures() => activation_reads(&Amount::Count {
            set: SetExpr::Matching {
                zone: ZoneExpr::Battlefield,
                filter: filter.clone(),
            },
        }),
        Amount::Count {
            set: SetExpr::Matching { zone, filter },
        } if match zone {
            ZoneExpr::Battlefield | ZoneExpr::Graveyards => true,
            ZoneExpr::Graveyard { of } => of.is_you(),
            _ => false,
        } =>
        {
            // CR 607.2d: the chosen type is read in before the set is.
            let mut rest = filter.clone();
            rest.0
                .retain(|atom| *atom != Atom::SourceChosenCreatureType {});
            let audited = match zone {
                ZoneExpr::Battlefield => Walk::audited_filter(zone, &rest),
                _ => Walk::audited_filter(&ZoneExpr::Graveyards, &rest),
            };
            audited.or_else(|_| {
                activation_reads(&Amount::Count {
                    set: SetExpr::Matching {
                        zone: zone.clone(),
                        filter: rest,
                    },
                })
            })
        }
        greatest @ Amount::Greatest { .. }
            if let Some((
                SetExpr::Matching {
                    zone: zone @ ZoneExpr::Battlefield,
                    filter,
                },
                stat,
            )) = greatest.greatest_stat()
                && (stat == Stat::ManaValue || filter.only_creatures()) =>
        {
            // "Other" leaves the source out.
            let other = Atom::IsNot {
                object: Ref::Source,
            };
            let mut rest = filter.clone();
            rest.0.retain(|atom| *atom != other);
            Walk::audited_filter(zone, &rest).or_else(|_| activation_reads(greatest))
        }
        amount => activation_reads(amount),
    }
}
