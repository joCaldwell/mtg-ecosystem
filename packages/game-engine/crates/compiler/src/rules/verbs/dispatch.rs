use super::*;

enum EffectFamily {
    ContinuousAndRules,
    ZonesAndCards,
    CombatAndCounters,
    ControlAndMisc,
}

/// Exhaustive classification of every AST `Effect` variant into its dispatch
/// family, or `None` for effects with no verb module. Preserves compile-time
/// exhaustiveness on `ast::Effect` without a wildcard arm.
fn effect_family(s: &ast::Effect) -> Option<EffectFamily> {
    use ast::Effect as E;
    match s {
        E::GainControl(_)
        | E::ExchangeControl(_)
        | E::LoseAbilities(_)
        | E::CantHaveAbilities(_)
        | E::Become(_)
        | E::ModifyCharacteristics(_)
        | E::Detain(_)
        | E::Cant(_)
        | E::CombatRule(_)
        | E::PlayerCombatRule(_)
        | E::PlayerRule(_)
        | E::PlayerGainAbilities(_)
        | E::Prohibit(_)
        | E::LegendRuleExemption(_)
        | E::GrantCastKeyword(_)
        | E::ModifySpellsCast(_)
        | E::CostModification(_)
        | E::UntapStepSuppression(_)
        | E::SetPt(_)
        | E::AdditionalLandPlays(_)
        | E::GainAbilities(_) => Some(EffectFamily::ContinuousAndRules),

        E::LookAt(_)
        | E::Variant27(_)
        | E::ManifestDread(_)
        | E::Reveal(_)
        | E::OptionalGroup(_)
        | E::ChooseObject(_)
        | E::ChooseRandom(_)
        | E::Draw(_)
        | E::Mill(_)
        | E::Discard(_)
        | E::Exile(_)
        | E::ReturnToHand(_)
        | E::MoveZone(_)
        | E::ExileUntil(_)
        | E::Discover(_)
        | E::CreateReplacement(_)
        | E::GrantLookPermission(_)
        | E::GrantPlayPermission(_)
        | E::PlayCard(_)
        | E::ShuffleIntoLibrary(_)
        | E::Variant110(_)
        | E::Search(_)
        | E::ScanLibrary(_)
        | E::Shuffle(_)
        | E::CopyStackObject(_)
        | E::CopyCard(_)
        | E::ChooseNewTargets(_)
        | E::ChangeTargets(_)
        | E::Counter(_) => Some(EffectFamily::ZonesAndCards),

        E::Variant104(_)
        | E::Variant25(_)
        | E::Variant37(_)
        | E::RemoveFromCombat(_)
        | E::TurnFace(_)
        | E::Unattach(_)
        | E::Destroy(_)
        | E::CreateToken(_)
        | E::CreateRole(_)
        | E::Incubate(_)
        | E::Goad(_)
        | E::Variant31(_)
        | E::UnlockDoor(_)
        | E::LockOrUnlockDoor(_)
        | E::Explore(_)
        | E::Connive(_)
        | E::Variant52(_)
        | E::TimeTravel(_)
        | E::Attach(_)
        | E::Fight(_)
        | E::FightEachOther(_)
        | E::GetCounters(_)
        | E::DoubleCounters(_)
        | E::PutCountersOf(_)
        | E::MoveCounters(_)
        | E::RemoveCounters(_)
        | E::Pump(_)
        | E::MultiplyPt(_)
        | E::SwitchPt(_)
        | E::Sacrifice(_)
        | E::Damage(_)
        | E::SelfReplacement(_)
        | E::PutCounters(_)
        | E::DistributeCounters(_)
        | E::Regenerate(_)
        | E::PreventDamage(_)
        | E::Airbend(_)
        | E::Earthbend(_)
        | E::Endure(_)
        | E::EmpowerJace(_)
        | E::Recruit(_)
        | E::Blight(_)
        | E::RedirectDamage(_) => Some(EffectFamily::CombatAndCounters),
        E::BecomeStatus(e) if e.status == ast::EffectBecomeStatusStatus::Plotted => {
            Some(EffectFamily::CombatAndCounters)
        }
        E::Variant32(e) if e.effect == ast::EffectVariant32Effect::Prepare => {
            Some(EffectFamily::CombatAndCounters)
        }
        E::Variant75(e)
            if matches!(
                e.effect,
                ast::EffectVariant75Effect::Monstrosity
                    | ast::EffectVariant75Effect::Adapt
                    | ast::EffectVariant75Effect::Support
                    | ast::EffectVariant75Effect::Bolster
            ) =>
        {
            Some(EffectFamily::CombatAndCounters)
        }

        E::CreateDelayedTrigger(_)
        | E::CreateReflexiveTrigger(_)
        | E::Choice(_)
        | E::ForEach(_)
        | E::Variant98(_)
        | E::SetLifeTotal(_)
        | E::DoubleLifeTotal(_)
        | E::ExchangeValues(_)
        | E::Variant103(_)
        | E::GetEmblem(_)
        | E::Venture(_)
        | E::SetDayNight(_)
        | E::AddPhases(_)
        | E::AddTurns(_)
        | E::Clash(_)
        | E::LoseUnspentMana(_)
        | E::SkipTime(_)
        | E::Variant4(_)
        | E::Variant53(_)
        | E::Simultaneous(_)
        | E::PayCost(_)
        | E::AddMana(_) => Some(EffectFamily::ControlAndMisc),

        E::AddSteps(_)
        | E::RollDice(_)
        | E::RollAgain(_)
        | E::FlipCoin(_)
        | E::LoseCounters(_)
        | E::DeclareTarget(_)
        | E::ChooseFriendOrFoe(_)
        | E::Color(_)
        | E::CardType(_)
        | E::CreatureType(_)
        | E::Variant20(_)
        | E::Number(_)
        | E::Parity(_)
        | E::CardName(_)
        | E::Type(_)
        | E::Flip(_)
        | E::Variant32(_)
        | E::BecomeStatus(_)
        | E::RepeatProcess(_)
        | E::VillainousChoice(_)
        | E::AssembleContraption(_)
        | E::ChaosEnsues(_)
        | E::Behold(_)
        | E::CollectEvidence(_)
        | E::Vote(_)
        | E::Amass(_)
        | E::Variant75(_)
        | E::ShufflePile(_)
        | E::SeparatePiles(_)
        | E::ChoosePile(_)
        | E::DoubleManaPool(_)
        | E::Fateseal(_)
        | E::PutSticker(_)
        | E::ExchangeLifeTotals(_)
        | E::ExchangeZones(_)
        | E::LookTopMayRevealForMana(_)
        | E::Modal(_)
        | E::ChangeText(_)
        | E::CastLimit(_)
        | E::TargetingAsThough(_)
        | E::LoyaltyActivationLimit(_)
        | E::EndEffectAction(_)
        | E::ControlPlayer(_)
        | E::BecomeBlocked(_)
        | E::ChooseOption(_)
        | E::ChooseDirection(_) => None,
    }
}

fn lower_delayed_trigger(
    cx: &mut StepCx<'_>,
    s: &ast::Effect,
    e: &ast::EffectCreateDelayedTrigger,
) -> Result<Instruction, Failure> {
    reads_only(
        s,
        &[
            "trigger",
            "effects",
            "occurrence",
            "nextOnly",
            "targets",
            "duration",
            "condition",
            "triggerTargets",
        ],
    )?;
    let until = (e.duration.as_deref())
        .map(|duration| {
            continuous::until(cx, Some(duration), None)
                .ok_or_else(|| unsupported("effects.steps", "verb:create-delayed-trigger:duration"))
        })
        .transpose()?;
    let mut watched = None;
    for object in compose::resolution_triggers::watched_refs(s, &e.trigger) {
        let named = referent::watched(cx, object)?;
        if watched.replace(named).is_some_and(|known| known != named) {
            return Err(unsupported(
                "effects.steps",
                "verb:create-delayed-trigger:trigger",
            ));
        }
    }
    compose::resolution_triggers::delayed(cx, e, until, watched)
}

/// CR 106.4, 605.5a, 608.2h: mana from a spell or ability that uses the
/// stack. The named player gets it, and is the "they" of its amount.
fn lower_resolving_mana(
    cx: &mut StepCx<'_>,
    s: &ast::Effect,
    e: &ast::EffectAddMana,
) -> Result<Instruction, Failure> {
    let player = match e.who.as_ref() {
        ast::PlayerRef::You(_) => PlayerExpr::you(cx.context),
        who => referent::player(cx, who)?.ok_or_else(|| operand("player", "unresolved"))?,
    };
    let own = player.is_you();
    let subject = (!own).then_some(&player);
    let (production, spend_restriction, until) =
        super::super::activations::lower_resolving_mana_output(s, e, cx.context, own, |amount| {
            match &e.for_each {
                Some(filter) => pilot_each_filter(cx, filter, amount, subject),
                None => cx.number_of(amount, subject),
            }
        })?;
    Ok(cx.act(Verb::AddMana {
        player,
        production,
        spend_restriction,
        until,
    }))
}

fn lower_add_mana(
    cx: &mut StepCx<'_>,
    s: &ast::Effect,
    e: &ast::EffectAddMana,
) -> Result<Instruction, Failure> {
    if !cx.event.is(kir::EventAct::TapsForMana) {
        return lower_resolving_mana(cx, s, e);
    }
    let bound = |colors| {
        ManaProduction::of([ManaOutput {
            colors,
            amount: Amount::fixed(1),
            split: ManaSplit::One,
        }])
    };
    let mut bound_production = None;
    let player = {
        match &*e.mana {
            ast::ManaProduction::What(what)
                if what.mana == ast::ManaProductionWhatMana::Produced =>
            {
                // CR 106.1b, 106.12a: the account must name the
                // producer of this event, whose settled types are read.
                if fixed_count(&what.amount) != Some(1)
                    || what.color_only
                    || !matches!(
                        referent::resolve(cx, &what.what),
                        Ok(Ref::EventObject {
                            role: kir::EventObjectRole::Subject
                        })
                    )
                {
                    return Err(unsupported(
                        "mana",
                        "verb:add-mana:unproved-production-types",
                    ));
                }
                bound_production = Some(bound(ManaColors::Produced {}));
            }
            // CR 106.12a, 607.2d: "of that color" is the chosen color only
            // when the event names it.
            ast::ManaProduction::TriggerEventColor(mana)
                if let Some(of) = cx.event.chosen_mana()
                    && fixed_count(&mana.amount) == Some(1) =>
            {
                bound_production = Some(bound(ManaColors::Chosen { of }));
            }
            ast::ManaProduction::TriggerEventColor(_) => {
                // The parent settles a bundle, not a color choice.
                // Another immediate child's chosen color is not a
                // member of this trigger's frozen event (CR 605.4a).
                return Err(unsupported(
                    "mana",
                    "trigger:mana-production:dependent-choice",
                ));
            }
            _ => {}
        }
        match e.who.as_ref() {
            ast::PlayerRef::You(_) => PlayerExpr::you(cx.context),
            // CR 603.2, 608.2h: the controller named by the account's
            // event object is the one recorded when it produced mana.
            ast::PlayerRef::Controller(controller)
                if matches!(
                    referent::resolve(cx, &controller.of)?,
                    Ref::EventObject {
                        role: kir::EventObjectRole::Subject
                    }
                ) =>
            {
                PlayerExpr::event(kir::EventPlayerRole::ControllerOfEventObject)
            }
            _ => referent::player(cx, &e.who)?.ok_or_else(|| operand("player", "unresolved"))?,
        }
    };
    let (production, spend_restriction, until) = super::super::activations::lower_mana_output(
        s,
        e,
        cx.context,
        None,
        bound_production,
        None,
    )?;
    Ok(cx.act(Verb::AddMana {
        player,
        production,
        spend_restriction,
        until,
    }))
}

fn dispatch_continuous_and_rules(
    cx: &mut StepCx<'_>,
    s: &ast::Effect,
) -> Result<Instruction, Failure> {
    use ast::Effect as E;
    let name = s.tag();
    match s {
        E::GainControl(e) => {
            reads_only(s, &["who", "what", "duration"])?;
            continuous::control(cx, &e.who, &e.what, e.duration.as_deref())
        }
        E::ExchangeControl(e) => {
            reads_only(s, &["what"])?;
            continuous::exchange_control(cx, &e.what)
        }
        E::LoseAbilities(e) => {
            reads_only(s, &["what", "removal", "duration"])?;
            continuous::lose_abilities(cx, &e.what, &e.removal, e.duration.as_deref())
        }
        E::CantHaveAbilities(e) => {
            reads_only(s, &["what", "abilities", "duration"])?;
            continuous::forbid_abilities(cx, &e.what, &e.abilities, e.duration.as_deref())
        }
        E::Become(e) => {
            reads_only(s, &["what", "spec", "duration"])?;
            continuous::lower_become(cx, &e.what, &e.spec, e.duration.as_deref())
        }
        E::ModifyCharacteristics(e) => {
            reads_only(
                s,
                &["what", "modifiers", "snapshot", "statedAs", "duration"],
            )?;
            let ast::LitEffectCreated::EffectCreated = e.snapshot;
            continuous::modify(
                cx,
                &e.what,
                &e.modifiers,
                e.stated_as,
                e.duration.as_deref(),
            )
        }
        // CR 701.35a: detain is two instructions; the block lowers it
        // through `lower_detain`, so a nested detain is not admitted.
        E::Detain(_) => Err(step(name, "nested")),
        E::Cant(e) => {
            reads_only(s, &["what", "action", "duration"])?;
            if *e.action == ast::CantAction::BeRegenerated {
                return regenerate::cant(cx, &e.what, required(name, &e.duration)?);
            }
            if let Some(deed) = crate::rules::statics::done_to(&e.action)? {
                return install::done_to(cx, &e.what, deed, required(name, &e.duration)?);
            }
            combat::lower(cx, &e.what, &e.action, required(name, &e.duration)?)
        }
        E::CombatRule(e) => {
            reads_only(s, &["what", "rule", "duration"])?;
            match &*e.rule {
                ast::CombatRule::AttackRestriction(x) if e.duration.is_none() => {
                    combat::cant_attack_you(cx, &e.what, x)
                }
                rule => combat::lower_rule(cx, &e.what, rule, required(name, &e.duration)?),
            }
        }
        E::PlayerCombatRule(e) => {
            reads_only(s, &["who", "rule", "duration"])?;
            combat::player_rule(cx, &e.who, &e.rule, required(name, &e.duration)?)
        }
        E::PlayerRule(e) => {
            reads_only(s, &["rule", "duration"])?;
            install::player_rule(cx, &e.duration, install::PlayerRule::Rule(&e.rule))
        }
        E::PlayerGainAbilities(e) => {
            reads_only(s, &["who", "abilities", "duration"])?;
            install::player_rule(cx, &e.duration, install::PlayerRule::Grant(e))
        }
        E::Prohibit(e) => {
            reads_only(s, &["prohibition", "duration"])?;
            install::prohibit(cx, e)
        }
        E::LegendRuleExemption(e) => {
            reads_only(s, &["what", "duration"])?;
            install::legend_rule_off(
                cx,
                e.what.as_deref().ok_or_else(|| step(name, "what"))?,
                required(name, &e.duration)?,
            )
        }
        E::GrantCastKeyword(e) => {
            reads_only(
                s,
                &["duration", "timing", "caster", "from", "what", "keyword"],
            )?;
            install::grant_cast_keyword(cx, e)
        }
        E::ModifySpellsCast(e) => {
            reads_only(s, &["duration", "scope", "modifiers"])?;
            install::modify_spells_cast(cx, e)
        }
        E::CostModification(e) => {
            reads_only(s, &["duration", "scope", "change", "bindings"])?;
            install::cost_modification(cx, e)
        }
        E::UntapStepSuppression(e) => {
            reads_only(s, &["what", "step", "duration"])?;
            install::untap_skip(cx, e)
        }
        E::SetPt(action) => continuous::set_pt(cx, action, false),
        E::AdditionalLandPlays(e) => {
            reads_only(s, &["allowance", "duration"])?;
            continuous::land_plays(cx, &e.allowance, &e.duration)
        }
        E::GainAbilities(e) => {
            reads_only(s, &["what", "abilities", "duration"])?;
            gain_abilities::lower(cx, &e.what, &e.abilities, e.duration.as_deref())
        }
        _ => unreachable!("classified by effect_family"),
    }
}

fn dispatch_zones_and_cards(cx: &mut StepCx<'_>, s: &ast::Effect) -> Result<Instruction, Failure> {
    use ast::Effect as E;
    match s {
        // CR 701.20a-b, 701.20e: a look or a reveal; a reorder of the
        // looked-at prefix is consumed with its put by the block loop.
        E::LookAt(_) => look::inspect(cx, s),
        E::Variant27(_) => manifest::lower(cx, s),
        E::ManifestDread(_) => manifest::dread(cx, s),
        E::Reveal(_) => reveal::inspect(cx, s),
        E::OptionalGroup(group) => reveal::outside(cx, s, group),
        // CR 608.2d: a choice among the cards of an inspected hand.
        E::ChooseObject(_) => choose_object::lower(cx, s),
        E::ChooseRandom(_) => random::player(cx, s),
        E::Draw(draw) => draw::lower(cx, draw),
        E::Mill(action) => mill::lower(cx, action),
        E::Discard(action) => discard::lower(cx, action),
        E::Exile(action) => exile::lower(cx, action),
        E::ReturnToHand(action) => return_to_hand::lower(cx, action),
        E::MoveZone(action) => move_zone::lower(cx, action),
        E::ExileUntil(e) => exile::lower_until(cx, e),
        E::Discover(e) => exile::discover(cx, e),
        E::CreateReplacement(e) => replacement::lower(cx, e),
        E::GrantLookPermission(e) => play_permission::look(cx, e),
        E::GrantPlayPermission(e) => play_permission::lower(cx, e),
        E::PlayCard(e) => play_card::lower(cx, e),
        E::ShuffleIntoLibrary(e) => {
            reads_only(s, &["who", "what", "library"])?;
            library::shuffle_into(cx, &e.who, &e.what, &e.library)
        }
        E::Variant110(e) => {
            reads_only(s, &["amount", "who"])?;
            let surveil = e.effect == ast::EffectVariant110Effect::Surveil;
            library::look(cx, e.who.as_deref(), &e.amount, surveil)
        }
        // A search run is lowered from its first step by the sentence loop.
        E::Search(e) => library::search(cx, s, e),
        E::ScanLibrary(_) => reveal::until(cx, s),
        E::Shuffle(e) => {
            // CR 701.23h: one shuffle ends every search before it.
            reads_only(s, &["who", "library", "coalesceEarlierLibrarySearches"])?;
            library::shuffle(cx, &e.who, &e.library)
        }
        E::CopyStackObject(e) => {
            reads_only(s, &["what", "who", "count", "retarget", "copyExceptions"])?;
            copy_spell::lower(cx, e)
        }
        E::CopyCard(e) => {
            reads_only(s, &["what", "who", "count"])?;
            copy_card::lower(cx, e)
        }
        E::ChooseNewTargets(e) => {
            reads_besides_offer(s, &["what", "who", "timing"])?;
            retarget::choose_new(cx, e)
        }
        E::ChangeTargets(e) => {
            reads_only(s, &["what", "who", "scope"])?;
            retarget::change_all(cx, e)
        }
        E::Counter(e) => {
            reads_only(s, &["what", "countered"])?;
            counter::lower(cx, e)
        }
        _ => unreachable!("classified by effect_family"),
    }
}

fn dispatch_combat_and_counters(
    cx: &mut StepCx<'_>,
    s: &ast::Effect,
) -> Result<Instruction, Failure> {
    use ast::Effect as E;
    let name = s.tag();
    match s {
        E::Variant104(e) => {
            if let Some(who) = e.who.as_deref() {
                reads_only(s, &["what", "who"])?;
                return tap::turn_by(cx, who, &e.what, e.effect);
            }
            reads_only(s, &["what"])?;
            match e.effect {
                ast::EffectVariant104Effect::Untap => tap::untap(cx, &e.what),
                ast::EffectVariant104Effect::Tap => tap::tap(cx, &e.what),
            }
        }
        E::Variant25(e) => match e.effect {
            ast::EffectVariant25Effect::Transform => {
                reads_only(s, &["what", "who"])?;
                let who = e.who.as_deref().ok_or_else(|| step(name, "who"))?;
                transform::lower(cx, &e.what, Some(who), kir::FaceTurn::Other)
            }
            ast::EffectVariant25Effect::Convert => Err(unlowered(s)),
        },
        // CR 610.4: "phases out until ..." and phasing in stay refused.
        E::Variant37(e) => match e.effect {
            ast::EffectVariant37Effect::PhaseOut => {
                reads_only(s, &["what"])?;
                phasing::phase_out(cx, &e.what)
            }
            ast::EffectVariant37Effect::PhaseIn => Err(unlowered(s)),
        },
        E::RemoveFromCombat(e) => {
            reads_only(s, &["what"])?;
            let what = named::acts_on(cx, &e.what, TargetRequirement::Permanent)?;
            Ok(cx.act(Verb::ClearStatus {
                what,
                status: kir::ClearedStatus::Combat,
            }))
        }
        E::TurnFace(e) => {
            reads_only(s, &["what", "who", "face", "characteristics"])?;
            let to = match (e.face, e.characteristics.as_deref()) {
                (ast::EffectTurnFaceFace::Up, None) => kir::FaceTurn::Up,
                (ast::EffectTurnFaceFace::Up, Some(_)) => {
                    return Err(step(name, "characteristics"));
                }
                (ast::EffectTurnFaceFace::Down, listing) => {
                    kir::FaceTurn::Down(move_zone::face_down(listing)?)
                }
            };
            transform::lower(cx, &e.what, e.who.as_deref(), to)
        }
        E::Unattach(e) => {
            reads_only(s, &["what", "from", "who"])?;
            attach::unattach(cx, e)
        }
        E::Destroy(e) => {
            reads_only(s, &["what", "regenerationForbidden"])?;
            destroy::lower(cx, &e.what, e.regeneration_forbidden.is_some())
        }
        E::CreateToken(e) => {
            reads_only(s, &["who", "count", "token", "forEach"])?;
            tokens::lower(
                cx,
                e.who.as_deref(),
                &e.count,
                &e.token,
                e.for_each.as_deref(),
            )
        }
        E::CreateRole(e) => {
            reads_only(s, &["who", "role", "count", "attachedTo", "forEach"])?;
            tokens::role(cx, e)
        }
        E::Incubate(e) => {
            reads_only(s, &["who", "amount", "times"])?;
            keyword_actions::incubate(cx, e)
        }
        E::Variant32(e) if e.effect == ast::EffectVariant32Effect::Prepare => {
            reads_only(s, &["what"])?;
            let on = if is_set(&e.what) {
                pilot_board_set(cx, &e.what, None)?
            } else {
                SetExpr::One {
                    object: pilot_object(cx, &e.what)?,
                }
            };
            Ok(cx.act(Verb::give_mark(on, kir::MarkName::Prepared)))
        }
        // CR 702.170c: "it becomes plotted", the card just exiled.
        E::BecomeStatus(e) if e.status == ast::EffectBecomeStatusStatus::Plotted => {
            reads_only(s, &["what", "status"])?;
            let on = named::live(cx, &e.what)?
                .filter(|set| {
                    matches!(
                        set,
                        SetExpr::Past {
                            of: kir::Past::Step { .. },
                            reached: Some(kir::ZoneExpr::Exile),
                            ..
                        }
                    )
                })
                .ok_or_else(|| operand("become_status_subject", variant(&*e.what)))?;
            Ok(cx.act(Verb::MarkExiled {
                on,
                designation: mtg_contracts::ExileDesignation::Plotted,
            }))
        }
        E::Goad(e) => {
            reads_only(s, &["what"])?;
            let on = if is_set(&e.what) {
                pilot_board_set(cx, &e.what, None)?
            } else {
                named::acts_on(cx, &e.what, TargetRequirement::Permanent)?
            };
            Ok(cx.act(Verb::give_mark(on, kir::MarkName::Goaded)))
        }
        // CR 701.60a.
        E::Variant31(e) => {
            reads_only(s, &["what"])?;
            let on = if is_set(&e.what) {
                pilot_board_set(cx, &e.what, None)?
            } else {
                named::acts_on(cx, &e.what, TargetRequirement::Permanent)?
            };
            Ok(cx.act(Verb::Mark {
                on: kir::MarkHolder::Objects(on),
                name: kir::MarkName::Suspected,
                change: match e.effect {
                    ast::EffectVariant31Effect::Suspect => kir::MarkChange::Give,
                    ast::EffectVariant31Effect::Unsuspect => kir::MarkChange::Take,
                },
            }))
        }
        E::UnlockDoor(e) => {
            reads_only(s, &["what"])?;
            keyword_actions::turn_door(cx, &e.what, false)
        }
        E::LockOrUnlockDoor(e) => {
            reads_only(s, &["what"])?;
            keyword_actions::turn_door(cx, &e.what, true)
        }
        E::Variant75(e) if e.effect == ast::EffectVariant75Effect::Monstrosity => {
            reads_only(s, &["amount"])?;
            keyword_actions::monstrosity(cx, &e.amount)
        }
        E::Variant75(e) if e.effect == ast::EffectVariant75Effect::Adapt => {
            reads_only(s, &["amount"])?;
            keyword_actions::adapt(cx, &e.amount)
        }
        E::EmpowerJace(e) => {
            reads_only(s, &["who", "amount"])?;
            keyword_actions::empower(cx, e)
        }
        E::Endure(e) => {
            reads_only(s, &["what", "amount"])?;
            keyword_actions::endure(cx, &e.what, &e.amount)
        }
        E::Blight(e) => {
            reads_only(s, &["who", "amount"])?;
            keyword_actions::blight(cx, &e.who, &e.amount)
        }
        E::Recruit(e) => {
            reads_only(s, &["action", "who"])?;
            keyword_actions::lower(cx, "recruit", &e.who, None, keyword_actions::recruit)
        }
        E::Earthbend(e) => {
            reads_only(s, &["who", "amount", "what"])?;
            if !matches!(&*e.who, ast::PlayerRef::You(_)) {
                return Err(step(name, "who"));
            }
            keyword_actions::earthbend(cx, &e.what, &e.amount)
        }
        E::Airbend(e) => {
            reads_only(s, &["who", "what"])?;
            if !matches!(&*e.who, ast::PlayerRef::You(_)) {
                return Err(step(name, "who"));
            }
            keyword_actions::airbend(cx, &e.what)
        }
        E::Explore(e) => {
            reads_only(s, &["what", "times"])?;
            keyword_actions::explore(cx, &e.what, e.times.as_deref())
        }
        E::Connive(e) => {
            reads_only(s, &["what", "amount"])?;
            keyword_actions::connive(cx, &e.what, e.amount.as_deref())
        }
        E::Variant75(e) if e.effect == ast::EffectVariant75Effect::Support => {
            reads_only(s, &["amount"])?;
            keyword_actions::support(cx, &e.amount)
        }
        E::Variant75(e) if e.effect == ast::EffectVariant75Effect::Bolster => {
            reads_only(s, &["amount"])?;
            keyword_actions::bolster(cx, &e.amount)
        }
        E::Variant52(e) => {
            reads_only(s, &["action", "who", "times", "forEach"])?;
            keyword_actions::action(cx, e)
        }
        E::TimeTravel(e) => {
            reads_only(s, &["who", "times"])?;
            keyword_actions::lower(
                cx,
                "time-travel",
                &e.who,
                e.times.as_deref(),
                keyword_actions::time_travel,
            )
        }
        E::Attach(e) => {
            reads_only(s, &["who", "what", "to"])?;
            attach::lower(cx, e)
        }
        E::Fight(e) => {
            reads_only(s, &["a", "b"])?;
            keyword_actions::fight(cx, &e.a, &e.b)
        }
        E::FightEachOther(e) => {
            reads_only(s, &["what"])?;
            keyword_actions::fight_each_other(cx, &e.what)
        }
        E::GetCounters(e) => {
            reads_only(s, &["who", "counter", "count", "forEach"])?;
            counters::player(cx, e)
        }
        E::DoubleCounters(e) => {
            reads_only(s, &["counter", "on"])?;
            counters::double(cx, e)
        }
        E::PutCountersOf(e) => {
            reads_only(s, &["counters", "on"])?;
            counters::put_of(cx, e)
        }
        E::MoveCounters(e) => {
            reads_only(s, &["counter", "count", "from", "to", "split"])?;
            counters::transfer(cx, e)
        }
        E::RemoveCounters(e) => {
            reads_only(s, &["from", "counter", "count", "forEach", "upTo"])?;
            counters::remove(cx, e)
        }
        E::Pump(e) => {
            reads_only(
                s,
                &[
                    "what",
                    "power",
                    "toughness",
                    "duration",
                    "forEach",
                    "forEachBeyond",
                ],
            )?;
            pump::lower(cx, e)
        }
        E::MultiplyPt(e) => {
            reads_only(s, &["what", "stat", "factor", "times", "duration"])?;
            pump::multiply(cx, e)
        }
        E::SwitchPt(e) => {
            reads_only(s, &["what", "duration"])?;
            pump::switch(cx, &e.what, required(name, &e.duration)?)
        }
        E::Sacrifice(action) => sacrifice::lower(cx, action),
        E::Damage(action) => damage::lower(cx, action),
        E::SelfReplacement(action) => damage::replacement(cx, action),
        E::PutCounters(action) => counters::lower(cx, action),
        E::DistributeCounters(action) => counters::distribute(cx, action),
        E::Regenerate(e) => {
            reads_only(s, &["what"])?;
            regenerate::lower(cx, &e.what)
        }
        E::PreventDamage(e) => {
            reads_only(s, &["prevention", "duration"])?;
            prevention::lower(cx, &e.prevention, required(name, &e.duration)?)
        }
        E::RedirectDamage(e) => {
            reads_only(s, &["redirection", "duration"])?;
            prevention::redirect(cx, &e.redirection, required(name, &e.duration)?)
        }
        _ => unreachable!("classified by effect_family"),
    }
}

fn dispatch_control_and_misc(cx: &mut StepCx<'_>, s: &ast::Effect) -> Result<Instruction, Failure> {
    use ast::Effect as E;
    let name = s.tag();
    match s {
        E::CreateDelayedTrigger(e) => lower_delayed_trigger(cx, s, e),
        // CR 603.12: the body of the payment it reads, or a reader of the
        // action printed just before it (`compose::control::peel`).
        E::CreateReflexiveTrigger(e) => {
            reads_only(s, &["event", "effects"])?;
            compose::resolution_triggers::reflexive(cx, e)
        }
        E::Choice(e) => {
            reads_only(s, &["who", "options", "duration"])?;
            instruction_choice(cx, e)
        }
        E::ForEach(e) => {
            reads_only(s, &["each", "effects", "processing"])?;
            for_each::lower(cx, &e.each, &e.effects)
        }
        E::Variant98(life) => life::lower(cx, life),
        E::DoubleLifeTotal(e) => {
            reads_only(s, &["who"])?;
            life::double(cx, &e.who)
        }
        E::SetLifeTotal(set) => life::lower_set(cx, name, set),
        E::ExchangeValues(exchange) => life::lower_exchange(cx, name, exchange),
        E::Variant103(result) => game_result::lower(cx, result),
        E::GetEmblem(e) => {
            reads_only(s, &["who", "abilities"])?;
            emblem::lower(cx, e)
        }
        E::AddPhases(phases) => add_phases::lower(cx, phases),
        E::Clash(clash) => clash::lower(cx, s, clash),
        E::PayCost(pay) => pay::lower(cx, s, pay),
        E::AddTurns(turns) => add_turns::lower(cx, turns),
        // CR 106.4: "that player loses all unspent mana".
        E::LoseUnspentMana(lost) => {
            reads_only(s, &["who"])?;
            let player = cx.doer(&lost.who)?;
            Ok(cx.act(Verb::LoseMana { player }))
        }
        E::SkipTime(skip) => skip::lower(cx, skip),
        E::Variant4(e) => {
            reads_only(s, &[])?;
            match e.effect {
                ast::EffectVariant4Effect::EndTurn => Ok(cx.act(Verb::EndTurn {})),
                ast::EffectVariant4Effect::EndCombat => Err(step(name, "end_combat")),
            }
        }
        E::Venture(e) => {
            reads_only(s, &["who"])?;
            let player = cx.doer(&e.who)?;
            Ok(cx.act(Verb::Venture { player, into: None }))
        }
        E::SetDayNight(e) => {
            reads_only(s, &["to"])?;
            Ok(cx.act(Verb::SetDayNight {
                to: crate::operands::day_night(e.to),
            }))
        }
        E::Variant53(e) => {
            reads_only(s, &["who"])?;
            if e.effect == ast::EffectVariant53Effect::RingTempts
                && matches!(e.who.as_ref(), ast::PlayerRef::You(_))
            {
                return Ok(emblem::tempt(cx));
            }
            let name = match e.effect {
                ast::EffectVariant53Effect::BecomeMonarch => kir::MarkName::Monarch,
                ast::EffectVariant53Effect::TakeInitiative => kir::MarkName::Initiative,
                ast::EffectVariant53Effect::Learn if matches!(&*e.who, ast::PlayerRef::You(_)) => {
                    return Ok(reveal::learn(cx));
                }
                _ => return Err(step(name, "unsupported_action_or_actor")),
            };
            let holder = cx.doer(&e.who)?;
            Ok(cx.act(Verb::Mark {
                on: kir::MarkHolder::Player(holder),
                name,
                change: kir::MarkChange::Give,
            }))
        }
        E::Simultaneous(e) => {
            reads_only(s, &["steps"])?;
            simultaneous::lower(cx, &e.steps)
        }
        E::AddMana(e) => lower_add_mana(cx, s, e),
        _ => unreachable!("classified by effect_family"),
    }
}

/// The dispatch table: one row per AST effect, with no default row. A row
/// reads its listed fields and rejects a step printing any other at that
/// field; an effect without a verb module rejects under its own name.
pub(super) fn lower_action(cx: &mut StepCx<'_>, s: &ast::Effect) -> Result<Instruction, Failure> {
    // CR 115.1, 601.2c, 608.2d: a peeled optional's target chooser is
    // announced through the step's own target path before its body reads
    // it; the optional wrap then names that slot as the chooser.
    if let Some((chooser, copy)) = compose::control::announced_decider(s) {
        cx.doer(chooser)?;
        let copy = crate::references::copied(s, copy);
        return lower_step(cx, &copy);
    }
    if crate::references::is_payment(s) {
        return pay::object(cx, s);
    }
    // CR 608.2c, 608.2h: an operand that names the member of the
    // instruction's player group reads each member in turn.
    if let Some((group, path)) = for_each::named_member(cx, s) {
        let players = cx.doer(group)?;
        return for_each::member_loop(cx, &path, players, |cx, _| lower_step(cx, s));
    }
    match effect_family(s) {
        Some(EffectFamily::ContinuousAndRules) => dispatch_continuous_and_rules(cx, s),
        Some(EffectFamily::ZonesAndCards) => dispatch_zones_and_cards(cx, s),
        Some(EffectFamily::CombatAndCounters) => dispatch_combat_and_counters(cx, s),
        Some(EffectFamily::ControlAndMisc) => dispatch_control_and_misc(cx, s),
        None => Err(unlowered(s)),
    }
}
