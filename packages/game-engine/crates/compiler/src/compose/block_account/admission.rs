//! Closed vocabulary and instruction positions for a block account.
use super::*;

/// The block shapes the account proves, by typed variant: a block or
/// quoted ability of a kind below, and instructions, static effects,
/// triggers, conditions, costs, amounts and durations of the variants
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
        N::Effect(effect) => {
            instruction_position(tree, path)?;
            if !admitted_effect(effect)
                && !hand_choice(tree, path, effect)
                && !object_choice::read_choice(tree, path)
                && !opponent_choice(effect)
                && !entry_choice(path, effect)
            {
                return Err(match effect {
                    // A secret choice is hidden until revealed; the public
                    // choice never stands in for it.
                    ast::Effect::ChooseObject(choice) if choice.secret.is_some() => {
                        no("hidden-choice")
                    }
                    ast::Effect::ChooseDirection(_) => no("seat-direction"),
                    _ => tag("effect"),
                });
            }
        }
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
        N::Condition(condition) if !admitted_condition(condition) => {
            return Err(tag("condition"));
        }
        N::Cost(ast::Cost::RevealChosenPlayer(_)) => return Err(no("hidden-choice")),
        N::Cost(cost) if !admitted_cost(cost) => return Err(tag("cost")),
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

fn admitted_effect(effect: &ast::Effect) -> bool {
    use ast::Effect as E;
    match effect {
        E::Variant76(e) => matches!(
            e.effect,
            ast::EffectVariant76Effect::Support
                | ast::EffectVariant76Effect::Adapt
                | ast::EffectVariant76Effect::Monstrosity
                | ast::EffectVariant76Effect::Bolster
        ),
        E::Variant25(change) => matches!(change.effect, ast::EffectVariant25Effect::Transform),
        E::CreateReplacement(replacement) => crate::rules::creates_replacement(replacement),
        E::Variant53(status) => matches!(
            status.effect,
            ast::EffectVariant53Effect::BecomeMonarch | ast::EffectVariant53Effect::RingTempts
        ),
        E::Variant32(e) => e.effect == ast::EffectVariant32Effect::Prepare,
        E::BecomeStatus(e) => e.status == ast::EffectBecomeStatusStatus::Plotted,
        E::Variant37(phase) => phase.effect == ast::EffectVariant37Effect::PhaseOut,
        // CR 701.40a, 701.58a: manifest and cloak.
        E::Variant27(_) => true,
        // CR 701.62a.
        E::ManifestDread(_) => true,
        // CR 601.2d, 608.2d: a count distributed among targets or chosen permanents; "you may" peels.
        E::DistributeCounters(distribute) => crate::rules::unqualified_distribution(distribute),
        _ => matches!(
            effect,
            E::Explore(_)
                | E::Airbend(_)
                | E::Blight(_)
                | E::Endure(_)
                | E::Recruit(_)
                | E::Connive(_)
                | E::DoubleCounters(_)
                | E::MoveCounters(_)
                | E::Goad(_)
                | E::AddMana(_)
                | E::GetEmblem(_)
                | E::SetDayNight(_)
                | E::AdditionalLandPlays(_)
                | E::Amass(_)
                | E::Attach(_)
                | E::Become(_)
                | E::UntapStepSuppression(_)
                | E::Cant(_)
                | E::CardType(_)
                | E::Choice(_)
                | E::Color(_)
                | E::Number(_)
                | E::Parity(_)
                | E::Type(_)
                | E::Variant20(_)
                | E::CombatRule(_)
                | E::PlayerCombatRule(_)
                | E::CopyStackObject(_)
                | E::CopyCard(_)
                | E::ChooseNewTargets(_)
                | E::ChangeTargets(_)
                | E::Counter(_)
                | E::CreateDelayedTrigger(_)
                | E::CreateReflexiveTrigger(_)
                | E::CreateToken(_)
                | E::Incubate(_)
                | E::CreatureType(_)
                | E::Damage(_)
                | E::DeclareTarget(_)
                | E::Destroy(_)
                | E::Detain(_)
                | E::Discard(_)
                | E::Discover(_)
                | E::Draw(_)
                | E::Exile(_)
                | E::ExileUntil(_)
                | E::Fight(_)
                | E::FlipCoin(_)
                | E::ChooseRandom(_)
                | E::SeparatePiles(_)
                | E::ChoosePile(_)
                | E::RollDice(_)
                | E::ForEach(_)
                | E::GainAbilities(_)
                | E::GainControl(_)
                | E::GrantCastKeyword(_)
                | E::ModifySpellsCast(_)
                | E::CostModification(_)
                | E::GrantPlayPermission(_)
                | E::GetCounters(_)
                | E::LookAt(_)
                | E::LoseAbilities(_)
                | E::CantHaveAbilities(_)
                | E::Mill(_)
                | E::Modal(_)
                | E::ModifyCharacteristics(_)
                | E::MoveZone(_)
                | E::OptionalGroup(_)
                | E::PayCost(_)
                | E::PlayCard(_)
                | E::PlayerRule(_)
                | E::PlayerGainAbilities(_)
                | E::PreventDamage(_)
                | E::RedirectDamage(_)
                | E::Prohibit(_)
                | E::MultiplyPt(_)
                | E::Pump(_)
                | E::PutCounters(_)
                | E::Regenerate(_)
                | E::RemoveFromCombat(_)
                | E::RemoveCounters(_)
                | E::RepeatProcess(_)
                | E::ReturnToHand(_)
                | E::Reveal(_)
                | E::Sacrifice(_)
                | E::ScanLibrary(_)
                | E::Search(_)
                | E::SelfReplacement(_)
                | E::SetPt(_)
                | E::SwitchPt(_)
                | E::Shuffle(_)
                | E::ShuffleIntoLibrary(_)
                | E::Simultaneous(_)
                | E::TimeTravel(_)
                | E::Variant52(_)
                | E::Variant99(_)
                | E::SetLifeTotal(_)
                | E::ExchangeControl(_)
                | E::ExchangeValues(_)
                | E::Variant104(_)
                | E::AddPhases(_)
                | E::AddTurns(_)
                | E::LoseUnspentMana(_)
                | E::SkipTime(_)
                | E::Variant4(_)
                | E::VillainousChoice(_)
                | E::ChooseFriendOrFoe(_)
                | E::Vote(_)
                | E::Variant105(_)
                | E::Variant111(_)
        ),
    }
}

/// CR 402.3, 608.2d: "choose ... from it" among the cards of a whole hand
/// an earlier step of the same instruction list revealed or looked at
/// (`rules::verbs::choose_object`). Every other choice of objects stays
/// unadmitted.
fn hand_choice(tree: &Tree<'_>, path: &str, effect: &ast::Effect) -> bool {
    let ast::Effect::ChooseObject(choice) = effect else {
        return false;
    };
    let ast::AmountCounterCountOn::ObjectRef(what) = choice.what.as_ref() else {
        return false;
    };
    let ast::ObjectRef::Filter(selection) = what.as_ref() else {
        return false;
    };
    if !matches!(
        selection.filter.from_among.as_deref(),
        Some(ast::ObjectRef::It(_) | ast::ObjectRef::Them(_))
    ) {
        return false;
    }
    let Some((list, at)) = step_position(path) else {
        return false;
    };
    tree.nodes.iter().any(|(other, nodes)| {
        step_position(other).is_some_and(|(other, before)| other == list && before < at)
            && nodes
                .iter()
                .any(|node| matches!(node, ast::AbilityNode::Effect(effect) if object_evidence::inspects_hand(effect)))
    })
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
            && choice.secret.is_none()
            && choice.optional.is_none()
            && choice.per_permanent_type.is_none())
}

/// CR 614.1c: "as this enters, choose a player"
/// (`rules::statics::entry::as_enters`).
fn entry_choice(path: &str, effect: &ast::Effect) -> bool {
    path.starts_with("/effect/")
        && matches!(effect, ast::Effect::ChooseObject(choice)
            if matches!(choice.what.as_ref(), ast::AmountCounterCountOn::PlayerRef(_)))
}

/// CR 700.3a: the paired moves read the preceding split, possibly via
/// an explicit pile choice. Follow siblings only, including across sentences.
pub(super) fn pile_operand(
    paths: &AbilityPaths<'_>,
    path: &str,
) -> Option<(String, StepResultRole)> {
    let (group, role) = if let Some(group) = path.strip_suffix("/steps/0/what") {
        (group, StepResultRole::Selection)
    } else {
        (
            path.strip_suffix("/steps/1/what")?,
            StepResultRole::Remainder,
        )
    };
    if !matches!(paths.effect(group), Some(ast::Effect::Simultaneous(_)))
        || !matches!(
            paths.object(&format!("{group}/steps/0/what")),
            Some(ast::ObjectRef::Variant(_))
        )
    {
        return None;
    }
    let previous = |step: &str| {
        previous_step(step).or_else(|| {
            let prior = prior_sentence(step.strip_suffix("/steps/0")?)?;
            let last = paths.sentence(&prior)?.steps.len().checked_sub(1)?;
            Some(format!("{prior}/steps/{last}"))
        })
    };
    let mut split = previous(group)?;
    if matches!(paths.effect(&split), Some(ast::Effect::ChoosePile(_))) {
        split = previous(&split)?;
    }
    matches!(paths.effect(&split), Some(ast::Effect::SeparatePiles(_))).then_some((split, role))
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
            | S::Control(_)
            | S::CostModification(_)
            | S::EntersPrepared(_)
            | S::EntersTapped(_)
            | S::EntersWithCounterChoice(_)
            | S::EntersWithCounters(_)
            | S::EntryChoice(_)
            | S::EntryCopy(_)
            | S::Group(_)
            | S::Modify(_)
            | S::LevelBand(_)
            | S::LookPermission(_)
            | S::ManaSpending(_)
            | S::OptionalUntap(_)
            | S::PaymentRestriction(_)
            | S::PlayRevealed(_)
            | S::PlayPermission(_)
            | S::PlayPermissionChoice(_)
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
        T::BecomesStatus(t) => t.status == ast::TriggerBecomesStatusStatus::Monstrous,
        T::UnlocksDoor(t) => matches!(t.who.as_ref(), ast::PlayerRef::You(_)),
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
                | T::Sacrifices(_)
                | T::Variant37(_)
        ),
    }
}

fn admitted_condition(condition: &ast::Condition) -> bool {
    use ast::Condition as C;
    if super::super::turn_facts::paid_cost_read(condition).is_some()
        || super::super::turn_facts::asks_tribute(condition)
    {
        return true;
    }
    // CR 601.2c, 601.2f: "if it targets [an object]" reads the announcing
    // spell's or ability's own targets; only a cost change lowers it.
    if matches!(condition, C::Targets(_)) {
        return true;
    }
    matches!(
        condition,
        C::Attacked(_)
            | C::CardsInHand(_)
            | C::CastCount(_)
            | C::CombatActionHistory(_)
            | C::Compare(_)
            | C::Conditions(_)
            | C::Control(_)
            | C::ControlCount(_)
            | C::ControlsSubset(_)
            | C::Count(_)
            | C::CurrentPhase(_)
            | C::DayNight(_)
            | C::DamageHistory(_)
            | C::DeclaredAttackers(_)
            | C::RingTempted(_)
            | C::RingBearerChoice(_)
            | C::StrictAttributeExtremum(_)
            | C::Designation(_)
            | C::HasDamageDealt(_)
            | C::IsFilter(_)
            | C::Kicked(_)
            | C::LifeChange(_)
            | C::LifeTotal(_)
            | C::ManaSpentToCast(_)
            | C::Not(_)
            | C::NotYourTurn(_)
            | C::OpponentCount(_)
            | C::Pays(_)
            | C::PlayerActionHistory(_)
            | C::PlayerCounters(_)
            | C::PrecedingAction(_)
            | C::PutActionHistory(_)
            | C::Remains(_)
            | C::Status(_)
            | C::TurnOf(_)
            | C::VoteResult(_)
            | C::Variant28(_)
            | C::WasAttacked(_)
            | C::WasCast(_)
            | C::YouDo(_)
            | C::YouDont(_)
            | C::IsDefendingPlayer(_)
            | C::YourTurn(_)
            | C::ZoneChangeHistory(_)
    )
}

fn admitted_cost(cost: &ast::Cost) -> bool {
    use ast::Cost as C;
    matches!(
        cost,
        C::Discard(_)
            | C::Return(_)
            | C::Blight(_)
            | C::Choice(_)
            | C::Exile(_)
            | C::Mana(_)
            | C::ManaAmount(_)
            | C::Energy(_)
            | C::PayLife(_)
            | C::PutCounters(_)
            | C::RemoveCounters(_)
            | C::Reveal(_)
            | C::Sacrifice(_)
            | C::TapObjects(_)
            | C::TapSelf(_)
            | C::Waterbend(_)
    )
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
            | A::PerPlayerExtremum(_)
            | A::PlayerActionCount(_)
            | A::PlayerCount(_)
            | A::Plus(_)
            | A::Product(_)
            | A::ReplacementEventQuantity(_)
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
        ("additional-costs", additional_costs.is_some()),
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
