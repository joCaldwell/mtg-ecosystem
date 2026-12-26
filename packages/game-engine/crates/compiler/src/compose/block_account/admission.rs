//! Closed vocabulary and instruction positions for a block account.
use super::*;

/// The block shapes the account proves, by typed variant: a block or
/// quoted ability of a kind below, and static effects, triggers, amounts
/// and durations of the variants
/// below, each instruction a member of a step list or a self-replacement's
/// original or replacing instruction. Any other variant declines as
/// `vocabulary:<field>=<tag>`, an instruction elsewhere as `scope:<field>`,
/// and a keyword's alternative, prototype, gift, companion, pairing, craft
/// or variable printing as `keyword:<field>`. A variant's fields are the
/// lowerers': each reads its complete instruction or rejects.
pub(super) fn unadmitted(tree: &Tree<'_>) -> Proof<()> {
    for (path, nodes) in &tree.nodes {
        for node in nodes {
            // The blocker probe may take the decline and keep scanning; the
            // account then returns the first decline it took.
            if let Err(Decline(reason)) = admitted_node(tree, path, node)
                && !super::super::probe::collect(&reason)
            {
                return Err(Decline(reason));
            }
        }
    }
    match super::super::probe::first_collected() {
        Some(reason) => Err(Decline(reason)),
        None => Ok(()),
    }
}

fn admitted_node(tree: &Tree<'_>, path: &str, node: &ast::AbilityNode<'_>) -> Proof<()> {
    use ast::AbilityNode as N;
    let tag = |field: &str| {
        let word = tree
            .at
            .get(path)
            .and_then(|&object| tree.word(object, field));
        Decline(format!("vocabulary:{field}={}", word.unwrap_or("?")))
    };
    match *node {
        N::Ability(ability) if !admitted_ability(ability) => return Err(tag("kind")),
        N::Effect(_) => instruction_position(tree, path)?,
        N::StaticEffect(effect) if !admitted_static(effect) => return Err(tag("static")),
        N::Trigger(ast::Trigger::Variant37(phase))
            if !matches!(
                phase.phase,
                ast::PhaseName::Cleanup
                    | ast::PhaseName::Combat
                    | ast::PhaseName::DrawStep
                    | ast::PhaseName::EndOfCombat
                    | ast::PhaseName::EndStep
                    | ast::PhaseName::Main
                    | ast::PhaseName::PostcombatMain
                    | ast::PhaseName::PrecombatMain
                    | ast::PhaseName::SecondMain
                    | ast::PhaseName::Upkeep
            ) =>
        {
            return Err(tag("phase"));
        }
        N::Trigger(trigger) if !admitted_trigger(trigger) => return Err(tag("trigger")),
        // CR 615.5: only a prevention's follow-up asks whether it prevented any.
        N::Condition(ast::Condition::DamagePrevented(_)) if path.contains("/prevention/after/") => {
        }
        N::Condition(ast::Condition::DamagePrevented(_)) => return Err(tag("condition")),
        // CR 615.5: only a prevention's follow-up reads what it prevented.
        N::Amount(ast::Amount::PreventionEventQuantity(_))
            if path.contains("/prevention/after/") => {}
        N::Amount(amount) if !admitted_amount(amount) => return Err(tag("amount")),
        N::Duration(duration) if !admitted_duration(duration) => {
            return Err(tag("duration"));
        }
        N::Keyword(keyword) => keyword_printing(keyword)?,
        _ => {}
    }
    Ok(())
}

/// An instruction is a step of a sentence or of a grouping instruction,
/// a sentence's "Otherwise" steps (CR 608.2c; each lowerer that reads
/// them proves its own shape, and every other one rejects the field),
/// a self-replacement's original or replacing instruction (or a step of
/// either's sequence), or an option of a choice between instructions (CR
/// 608.2d; its lowerer proves each option's shape); one anywhere else
/// declines as `scope:<field>`.
fn instruction_position(tree: &Tree<'_>, path: &str) -> Proof<()> {
    use ast::AbilityNode as N;
    let Some((parent, field)) = holder(path) else {
        return Ok(());
    };
    let instruction = |at: &str| tree.nodes(at).any(|node| matches!(node, N::Effect(_)));
    let outer = holder(parent).map(|(_, outer)| outer);
    let proved = match field {
        "steps" => {
            tree.nodes(parent)
                .any(|node| matches!(node, N::Sentence(_) | N::Effect(_)))
                || matches!(outer, Some("original" | "instead"))
                || (outer == Some("otherwise")
                    && holder(parent).is_some_and(|(sentence, _)| {
                        tree.nodes(sentence)
                            .any(|node| matches!(node, N::Sentence(_)))
                    }))
        }
        "original" | "instead" => instruction(parent),
        "options" => tree.nodes(parent).any(|node| {
            matches!(
                node,
                N::Effect(ast::Effect::Choice(_) | ast::Effect::VillainousChoice(_))
            )
        }),
        _ => false,
    };
    if proved {
        return Ok(());
    }
    let field = if field == "steps" {
        outer.unwrap_or(field)
    } else {
        field
    };
    Err(Decline(format!("scope:{field}")))
}

fn admitted_ability(ability: &ast::Ability) -> bool {
    use ast::Ability as A;
    matches!(
        ability,
        A::Activated(_)
            | A::AdditionalCost(_)
            | A::CaseSolve(_)
            | A::Chapter(_)
            | A::Keywords(_)
            | A::Loyalty(_)
            | A::Spell(_)
            | A::Static(_)
            | A::Triggered(_)
    )
        // CR 614.12c: an anchor-word choice is admitted once split from
        // its options; an unsplit one is refused.
        || matches!(ability, A::ClassLevelBar(bar) if bar.abilities.is_empty())
        || matches!(ability, A::AnchorWords(anchor) if anchor.options.is_empty())
        // CR 607.2h: an exert cost is admitted once split from its trigger.
        || matches!(ability, A::ExertOnAttack(exert) if exert.reflexive.is_none())
}

/// CR 608.2d: "choose an opponent", a public choice of yours that the
/// following instructions name as "that player"
/// (`rules::verbs::choose_object::decide`). Every other choice of a player
/// stays unadmitted.
pub(super) fn opponent_choice(effect: &ast::Effect) -> bool {
    matches!(effect, ast::Effect::ChooseObject(choice)
        if matches!(choice.who.as_ref(), ast::PlayerRef::You(_))
            && matches!(choice.what.as_ref(), ast::AmountCounterCountOn::PlayerRef(who)
                if matches!(**who, ast::PlayerRef::AnOpponent(_)))
            && choice.r#for.is_none()
            && choice.optional.is_none()
            && choice.per_permanent_type.is_none())
}

/// CR 700.3a: the separation whose pile, or other pile, the mention at `path`
/// names: the one before its instruction, in its sentence or an earlier one.
pub(super) fn pile_operand(paths: &AbilityPaths<'_>, path: &str) -> Option<ResolvedRef> {
    let part = match paths.object(path)? {
        ast::ObjectRef::Rest(_) => Past::Rest,
        _ => Past::Picked,
    };
    let mut step = discourse::mode_step(path)?.to_owned();
    loop {
        step = previous_step(&step).or_else(|| {
            let outer = step.strip_suffix("/steps/0")?;
            // A step of several done together is preceded by what they are.
            if paths.effect(outer).is_some() {
                return Some(outer.to_owned());
            }
            let prior = prior_sentence(outer)?;
            let last = paths.sentence(&prior)?.steps.len().checked_sub(1)?;
            Some(format!("{prior}/steps/{last}"))
        })?;
        if matches!(paths.effect(&step), Some(ast::Effect::SeparatePiles(_))) {
            return Some(ResolvedRef::Past(part(step)));
        }
    }
}

/// A reveal or look whose cards are one whole hand.
fn admitted_static(effect: &ast::StaticEffect) -> bool {
    use ast::StaticEffect as S;
    matches!(
        effect,
        S::CrewContribution(_)
            | S::AdditionalLandPlays(_)
            | S::AdditionalTriggers(_)
            | S::TriggerSuppression(_)
            | S::AlternativeCost(_)
            | S::AsEnters(_)
            | S::AsTurnedFaceUp(_)
            | S::BeginOnBattlefield(_)
            | S::Cant(_)
            | S::CastLimit(_)
            | S::CastRestriction(_)
            | S::CastSpellAbilities(_)
            | S::CdaColors(_)
            | S::CdaPt(_)
            | S::CdaTypes(_)
            | S::CombatRule(_)
            | S::Conditional(_)
            | S::CommanderEligibility(_)
            | S::CastTiming(_)
            | S::Control(_)
            | S::CostModification(_)
            | S::EntersPrepared(_)
            | S::EntersTapped(_)
            | S::EntersWithAbilities(_)
            | S::EntersWithCounterChoice(_)
            | S::EntersWithCounters(_)
            | S::EntryChoice(_)
            | S::EntryCopy(_)
            | S::Group(_)
            | S::Modify(_)
            | S::LegendRuleExemption(_)
            | S::LevelBand(_)
            | S::StationBand(_)
            | S::LookPermission(_)
            | S::ManaSpending(_)
            | S::OptionalUntap(_)
            | S::PaymentRestriction(_)
            | S::PlayRevealed(_)
            | S::PlayPermission(_)
            | S::PlayerAbilities(_)
            | S::SkipTime(_)
            | S::PlayerCombatRule(_)
            | S::PlayerRule(_)
            | S::PreventDamage(_)
            | S::Reveal(_)
            | S::RedirectDamage(_)
            | S::Prohibit(_)
            | S::Replacement(_)
            | S::UntapStepSuppression(_)
            | S::UntapDuringStep(_)
            | S::UntapStepLimit(_)
    )
}

fn admitted_trigger(trigger: &ast::Trigger) -> bool {
    if matches!(
        trigger,
        ast::Trigger::TapsForMana(_) | ast::Trigger::AddsManaFromAbility(_)
    ) {
        return true;
    }
    use ast::Trigger as T;
    match trigger {
        T::Variant51(t) => t.trigger == ast::TriggerVariant51Trigger::ChoosesRingBearer,
        T::BecomesClassLevel(t) => {
            matches!(&*t.what, ast::ObjectRef::This(this) if this.noun == "class")
        }
        T::BecomesStatus(t) => super::super::events::became(t.status).is_some(),
        T::UnlocksDoor(t) => matches!(t.who.as_ref(), ast::PlayerRef::You(_)),
        T::FullyUnlocks(t) => matches!(t.who.as_ref(), ast::PlayerRef::You(_)),
        T::Recipient(t) => super::super::events::card_crews(t),
        T::Variant34(t) => matches!(
            t.trigger,
            ast::TriggerVariant34Trigger::Explores | ast::TriggerVariant34Trigger::Connives
        ),
        T::Variant25(_) => true,
        T::Exerts(t) => matches!(&*t.who, ast::PlayerRef::You(_)),
        // CR 603.8: a state trigger reads only its condition.
        T::State(_) => trigger.first_unread_field(&["condition"]).is_none(),
        T::PutIntoZone(put) => {
            super::super::events::leave_destination(put).is_some()
                || super::super::events::put_into_exile(put).is_some()
        }
        T::Variant33(_) | T::Transforms(_) => true,
        _ if super::super::events::acting_player(trigger).is_some() => true,
        _ => matches!(
            trigger,
            T::AnyOf(_)
                | T::Activate(_)
                | T::EventGated(_)
                | T::Attacks(_)
                | T::AttacksAndIsntBlocked(_)
                | T::BecomesBlocked(_)
                | T::BecomesTarget(_)
                | T::PlayerBecomesTarget(_)
                | T::BecomesAttached(_)
                | T::BecomesUnattached(_)
                | T::Blocks(_)
                | T::Cast(_)
                | T::Copy(_)
                | T::CounterChange(_)
                | T::CreatesToken(_)
                | T::Cycle(_)
                | T::DealsDamage(_)
                | T::DayNightChanges(_)
                | T::Dies(_)
                | T::Discards(_)
                | T::CoinFlip(_)
                | T::Mills(_)
                | T::Draws(_)
                | T::Enters(_)
                | T::FirstEachTurn(_)
                | T::DamageToPlayerPrevented(_)
                | T::GainsLife(_)
                | T::IsAttacked(_)
                | T::IsDealtDamage(_)
                | T::LosesLife(_)
                | T::PlayerDealtDamage(_)
                | T::Leaves(_)
                | T::LeavesZone(_)
                | T::PhaseInTurn(_)
                | T::PlayerAttacks(_)
                | T::YouAttack(_)
                | T::Plays(_)
                | T::PutIntoGraveyard(_)
                | T::Exploits(_)
                | T::Sacrifices(_)
                | T::Variant37(_)
        ),
    }
}

fn admitted_amount(amount: &ast::Amount) -> bool {
    use ast::Amount as A;
    matches!(
        amount,
        A::Attribute(_)
            | A::AttackedPlayerCount(_)
            | A::AttributeExtremum(_)
            | A::AttributeSum(_)
            | A::CastCount(_)
            | A::CombatHistoryCount(_)
            | A::Chosen(_)
            | A::ChosenNumber(_)
            | A::CommanderColorIdentityCount(_)
            | A::Count(_)
            | A::CounterCount(_)
            | A::Devotion(_)
            | A::DiceResult(_)
            | A::DistinctCount(_)
            | A::Fixed(_)
            | A::GreaterOf(_)
            | A::Half(_)
            | A::Third(_)
            | A::LifeTotalExtremum(_)
            | A::KickerCount(_)
            | A::LifeChange(_)
            | A::LifeTotal(_)
            | A::ManaSpent(_)
            | A::ManaSymbols(_)
            | A::Minus(_)
            | A::MutationCount(_)
            | A::OpponentCount(_)
            | A::PartySize(_)
            | A::PerPlayerExtremum(_)
            | A::PlayerActionCount(_)
            | A::PlayerCount(_)
            | A::Plus(_)
            | A::Product(_)
            | A::ReplacementEventQuantity(_)
            | A::Speed(_)
            | A::UnlockedDoorCount(_)
            | A::StartingLifeTotal(_)
            | A::ThatMuch(_)
            | A::Twice(_)
            | A::Variant(_)
            | A::VoteCount(_)
            | A::X(_)
            | A::TargetCount(_)
    )
}

fn admitted_duration(duration: &ast::Duration) -> bool {
    use ast::Duration as D;
    matches!(
        duration,
        D::RestOfGame(_)
            | D::AsLongAs(_)
            | D::EndOfTurn(_)
            | D::EndOfCombat(_)
            | D::ThisTurn(_)
            | D::ThisCombat(_)
            | D::YourNextTurn(_)
            | D::EndOfYourNextTurn(_)
            | D::YourNextUpkeep(_)
            | D::DuringNextTurnOf(_)
            | D::UntilNextLinkedExile(_)
    )
}

/// CR 702: a keyword printing the account reads is its name, costs,
/// restriction, amount, bindings and protection or enchant filters; its
/// other printings (an alternative cost's additional costs, a prototype,
/// a gift, a companion condition, a pairing, variable
/// constraints, an enchanted player) decline. Cost modifications decline
/// in the walk, with their keyword's position.
fn keyword_printing(keyword: &ast::KeywordInstance) -> Proof<()> {
    let ast::KeywordInstance {
        keyword: _,
        cost: _,
        cost_modifications: _,
        restriction: _,
        amount: _,
        bindings: _,
        from: _,
        filter: _,
        variable_constraints,
        materials,
        companion,
        paired_with,
        enchant_player,
        prototype,
        additional_costs,
        gift,
    } = keyword;
    for (field, printed) in [
        (
            "additional-costs",
            additional_costs.is_some() && keyword.keyword != "kicker",
        ),
        ("companion", companion.is_some()),
        (
            "enchant-player:attachment-host",
            enchant_player.is_some_and(|host| {
                host != ast::KeywordInstanceEnchantPlayer::Player || keyword.keyword != "enchant"
            }),
        ),
        ("gift", gift.is_some() && keyword.keyword != "gift"),
        (
            "materials",
            materials.is_some() && keyword.keyword != "craft",
        ),
        // CR 702.124j: a pairing names a card, not an object.
        (
            "paired-with",
            paired_with.is_some() && keyword.keyword != "partner with",
        ),
        ("prototype", prototype.is_some()),
        ("variable-constraints", variable_constraints.is_some()),
    ] {
        if printed {
            return Err(Decline(format!("keyword:{field}")));
        }
    }
    Ok(())
}
