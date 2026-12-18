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
                && !kept_choice(tree, path, effect)
                && !opponent_choice(effect)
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
                ast::PhaseName::Combat
                    | ast::PhaseName::DrawStep
                    | ast::PhaseName::EndOfCombat
                    | ast::PhaseName::EndStep
                    | ast::PhaseName::PostcombatMain
                    | ast::PhaseName::PrecombatMain
                    | ast::PhaseName::SecondMain
                    | ast::PhaseName::Upkeep
            ) =>
        {
            return Err(tag("phase"));
        }
        N::Trigger(trigger) if !admitted_trigger(trigger) => return Err(tag("trigger")),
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
        "options" => tree
            .nodes(parent)
            .any(|node| matches!(node, N::Effect(ast::Effect::Choice(_)))),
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
}

fn admitted_effect(effect: &ast::Effect) -> bool {
    use ast::Effect as E;
    match effect {
        E::Variant76(e) => matches!(
            e.effect,
            ast::EffectVariant76Effect::Support
                | ast::EffectVariant76Effect::Monstrosity
                | ast::EffectVariant76Effect::Bolster
        ),
        E::Variant25(change) => matches!(change.effect, ast::EffectVariant25Effect::Transform),
        E::CreateReplacement(replacement) => crate::rules::move_exile(replacement).is_ok(),
        E::Variant53(status) => matches!(
            status.effect,
            ast::EffectVariant53Effect::BecomeMonarch | ast::EffectVariant53Effect::RingTempts
        ),
        E::Variant32(e) => e.effect == ast::EffectVariant32Effect::Prepare,
        E::Variant37(phase) => phase.effect == ast::EffectVariant37Effect::PhaseOut,
        // CR 701.40a: manifest, never cloak.
        E::Variant27(manifest) => manifest.effect == ast::EffectVariant27Effect::Manifest,
        // CR 701.62a.
        E::ManifestDread(_) => true,
        // CR 601.2d, 608.2d: a count distributed among targets or chosen permanents; "you may" peels.
        E::DistributeCounters(distribute) => crate::rules::unqualified_distribution(distribute),
        _ => matches!(
            effect,
            E::Explore(_)
                | E::Connive(_)
                | E::DoubleCounters(_)
                | E::MoveCounters(_)
                | E::Goad(_)
                | E::AddMana(_)
                | E::GetEmblem(_)
                | E::AdditionalLandPlays(_)
                | E::Amass(_)
                | E::Attach(_)
                | E::Become(_)
                | E::UntapStepSuppression(_)
                | E::Cant(_)
                | E::CardType(_)
                | E::Choice(_)
                | E::Color(_)
                | E::CombatRule(_)
                | E::CopyStackObject(_)
                | E::CopyCard(_)
                | E::ChooseNewTargets(_)
                | E::ChangeTargets(_)
                | E::Counter(_)
                | E::CreateDelayedTrigger(_)
                | E::CreateReflexiveTrigger(_)
                | E::CreateToken(_)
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
                | E::Prohibit(_)
                | E::MultiplyPt(_)
                | E::Pump(_)
                | E::PutCounters(_)
                | E::Regenerate(_)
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
                | E::Variant104(_)
                | E::AddPhases(_)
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

/// CR 101.4, 608.2c: a public choice of a kept set for each player (or by
/// you, `for` each player) that the next step, or the first step of the
/// next sentence, reads as "sacrifice the rest" (`rules::verbs::choose_object::keep`).
fn kept_choice(tree: &Tree<'_>, path: &str, effect: &ast::Effect) -> bool {
    let ast::Effect::ChooseObject(choice) = effect else {
        return false;
    };
    if choice.secret.is_some()
        || (matches!(choice.who.as_ref(), ast::PlayerRef::You(_)) && choice.r#for.is_none())
    {
        return false;
    }
    let Some((sentence, step)) = path.rsplit_once("/steps/") else {
        return false;
    };
    let Ok(step) = step.parse::<usize>() else {
        return false;
    };
    let next_sentence = sentence.rsplit_once('/').and_then(|(list, index)| {
        Some(format!(
            "{list}/{}/steps/0",
            index.parse::<usize>().ok()? + 1
        ))
    });
    let next_step = format!("{sentence}/steps/{}", step + 1);
    let reader = if tree.nodes.contains_key(&next_step) {
        next_step
    } else {
        let Some(next_sentence) = next_sentence else {
            return false;
        };
        next_sentence
    };
    tree.nodes.get(&reader).is_some_and(|nodes| {
        nodes.iter().any(|node| {
            matches!(node, ast::AbilityNode::Effect(ast::Effect::Sacrifice(sacrifice))
                if matches!(sacrifice.what.as_ref(), ast::ObjectRef::Rest(_)))
        })
    })
}

/// The kept-set choice ([`kept_choice`]) whose "rest" the step `step`
/// sacrifices: the step before it, or the last step of the sentence before.
pub(super) fn kept_choice_of(paths: &AbilityPaths<'_>, step: &str) -> Option<String> {
    let choice = match previous_step(step) {
        Some(previous) => previous,
        None => {
            let (sentence, _) = step.rsplit_once("/steps/")?;
            let prior = prior_sentence(sentence)?;
            if paths.effect(&format!("{prior}/steps/1")).is_some() {
                return None;
            }
            format!("{prior}/steps/0")
        }
    };
    matches!(paths.effect(&choice), Some(ast::Effect::ChooseObject(c))
        if !matches!(c.who.as_ref(), ast::PlayerRef::You(_)) || c.r#for.is_some())
    .then_some(choice)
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
