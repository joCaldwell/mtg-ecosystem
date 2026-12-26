//! Quantity, damage and mana replacement lowering (CR 614.1a, 614.16, 616).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use kir::{EventChange, ReplacedEvent, Replacement};
use mtg_contracts::QuantityModification;

/// A replacement a permanent's static ability states (CR 604.1, 614.1).
pub(super) fn replacement_rule(event: ReplacedEvent, change: EventChange) -> StaticAbility {
    rule(
        FunctioningZone::Battlefield,
        Rule::Replacement {
            replacement: Replacement::each(event, change),
        },
        None,
    )
}

/// Who states a replacement: a static ability (CR 604.1), or an instruction
/// that creates the effect (CR 611.2). Each reads players and objects its
/// own way.
pub(in crate::rules) trait Replacing {
    fn uses(
        &self,
        occurrence: ast::EffectCreateDelayedTriggerOccurrence,
    ) -> Option<kir::ReplacementUses>;
    /// CR 609.7a: a source named now or chosen on resolution.
    fn dealer(&mut self, by: &ast::DamagePreventionBy) -> Result<Scope, Failure>;
    fn destination(&mut self, to: &ast::ConditionTargetsTarget) -> Result<Ref, Failure>;
    /// Where its words about players stand.
    fn people(&mut self) -> Box<dyn crate::operands::Place + '_>;
    /// The players whose event it watches.
    fn player(&mut self, who: &ast::PlayerRef) -> Result<PlayerExpr, Failure> {
        crate::operands::player(who, &mut *self.people())
    }
    /// The one object `what` names, or every one with the facts it gives.
    fn one(&mut self, what: &ast::ObjectRef) -> Result<Scope, Failure>;
    /// The place `filter`'s words stand in.
    fn place(&mut self, filter: &ast::ObjectFilter) -> Box<dyn crate::operands::Place + '_>;

    /// CR 115.4: the one recipient the text announces.
    fn announced(&mut self, _to: &ast::ObjectRef) -> Result<Option<kir::EventRecipients>, Failure> {
        Ok(None)
    }

    /// CR 609.7a: the sources of damage `what` names, read from their
    /// damage-time facts.
    fn source(&mut self, what: &ast::ObjectRef) -> Result<Scope, Failure> {
        match crate::operands::described(what) {
            Some(filter) => crate::operands::sources(filter, &mut *self.place(filter)),
            None => self.one(what),
        }
    }

    /// CR 120.1, 122.1: the players and permanents a rule about damage or
    /// counters names.
    fn recipients(
        &mut self,
        to: &[ast::ConditionTargetsTarget],
    ) -> Result<kir::EventRecipients, Failure> {
        use ast::ConditionTargetsTarget::{ObjectRef, PlayerRef};
        if let [ObjectRef(what)] = to
            && let Some(announced) = self.announced(what)?
        {
            return Ok(announced);
        }
        let mut out = kir::EventRecipients {
            players: None,
            permanents: None,
        };
        for item in to {
            let part = match item {
                PlayerRef(who) => kir::EventRecipients {
                    players: Some(self.player(who)?),
                    permanents: None,
                },
                ObjectRef(what) => match crate::operands::described(what) {
                    Some(filter) => crate::operands::recipients(filter, &mut *self.place(filter))?,
                    None => kir::EventRecipients {
                        players: None,
                        permanents: Some(self.one(what)?),
                    },
                },
            };
            if out.players.is_some() && part.players.is_some()
                || out.permanents.is_some() && part.permanents.is_some()
            {
                return Err(gap("damage:recipient:repeated"));
            }
            out.players = out.players.or(part.players);
            out.permanents = out.permanents.or(part.permanents);
        }
        Ok(out)
    }
    fn body(
        &self,
        replacement: Replacement,
        sentences: &[ast::Sentence],
    ) -> Result<Replacement, Failure>;
}

impl Replacing for &StaticSite<'_> {
    fn uses(
        &self,
        occurrence: ast::EffectCreateDelayedTriggerOccurrence,
    ) -> Option<kir::ReplacementUses> {
        (occurrence == ast::EffectCreateDelayedTriggerOccurrence::Each)
            .then_some(kir::ReplacementUses::Each)
    }

    fn dealer(&mut self, by: &ast::DamagePreventionBy) -> Result<Scope, Failure> {
        match by {
            ast::DamagePreventionBy::ObjectRef(what) => self.source(what),
            _ => Err(gap("damage:source-choice")),
        }
    }

    fn destination(&mut self, to: &ast::ConditionTargetsTarget) -> Result<Ref, Failure> {
        let ast::ConditionTargetsTarget::ObjectRef(what) = to else {
            return Err(gap("redirect:destination"));
        };
        match scope(what, false)? {
            Scope::Source => Ok(Ref::Source),
            on if on.attachment().is_some() => Ok(Ref::AttachedTo),
            _ => Err(gap("redirect:destination")),
        }
    }

    fn people(&mut self) -> Box<dyn crate::operands::Place + '_> {
        Box::new(Printed::rule().naming(self.vars))
    }

    fn one(&mut self, what: &ast::ObjectRef) -> Result<Scope, Failure> {
        scope(what, false)
    }

    fn place(&mut self, _filter: &ast::ObjectFilter) -> Box<dyn crate::operands::Place + '_> {
        Box::new(Printed::rule())
    }

    fn body(
        &self,
        replacement: Replacement,
        sentences: &[ast::Sentence],
    ) -> Result<Replacement, Failure> {
        if sentences.len() == 1 {
            plain_steps(sentences).ok_or_else(|| gap("replacement:body:control"))?;
            return with_body(replacement, sentences, self.block, self.vars, false);
        }
        let lower = body_program(&replacement, self.block, self.vars, false);
        let body = body_node((self.sentences)(sentences, &lower)?);
        Ok(Replacement {
            then: Some(Box::new(body)),
            ..replacement
        })
    }
}

/// The replacement of damage or a counted event `r` states, without its
/// condition.
pub(in crate::rules) fn stated_replacement(
    r: &ast::ReplacementInstruction,
    by: &mut dyn Replacing,
) -> Result<Replacement, Failure> {
    match &*r.event {
        ast::ReplacementEvent::CreateToken(event) => token_replacement(r, event, by),
        ast::ReplacementEvent::Damage(event) => damage_replacement(r, event, by),
        _ => quantity_replacement(r, by),
    }
}

/// CR 107.1a: "half that much, rounded up/down".
fn half(x: &ast::ReplacementInstructionReplaceModifyQuantityChangeHalf) -> QuantityModification {
    QuantityModification::Half {
        round_up: x.round == ast::EffectTurnFaceFace::Up,
    }
}

/// CR 614.1a, 120.8: "If [a source] would deal damage to [recipients], it
/// deals double/triple/that much plus N damage instead." CR 614.6: or
/// something else happens instead.
fn damage_replacement(
    r: &ast::ReplacementInstruction,
    event: &ast::ReplacementEventDamage,
    by: &mut dyn Replacing,
) -> Result<Replacement, Failure> {
    let uses = by.uses(r.occurrence);
    let (Some(uses), None) = (uses, &r.optional) else {
        return Err(gap("replacement:damage:qualifier"));
    };
    use ast::ReplacementInstructionReplace as R;
    let of_event = kir::DamageEvent {
        incoming: prevention::threshold(event.quantity.as_deref())?,
        by: (event.source.as_deref())
            .map(|what| by.source(what))
            .transpose()?
            // "A source" says nothing about it.
            .filter(|by| *by != Scope::matching(Pred::default())),
        to: (event.to.as_deref())
            .map(|to| by.recipients(to))
            .transpose()?,
        ..kir::DamageEvent::new(super::verbs::damage_kind(event.kind))
    };
    let replaced = |event, change| Replacement {
        uses,
        ..Replacement::each(ReplacedEvent::Damage(event), change)
    };
    let modify = match &*r.replace {
        R::ModifyQuantity(modify) => modify,
        // CR 614.6, 700.1: the damage is never dealt; the instructions
        // happen instead, once for each recipient, and for each source when
        // the event is what one source would deal.
        R::Effects(result) => {
            let each = kir::DamageEvent {
                each_source: event.source.is_some(),
                each_recipient: true,
                ..of_event
            };
            return by.body(replaced(each, EventChange::Nothing), &result.effects);
        }
        _ => return Err(gap("replacement:damage:replace")),
    };
    use ast::ReplacementInstructionReplaceModifyQuantityChange as M;
    let change = match &*modify.change {
        M::Multiply(x) if x.factor >= 2 => QuantityModification::Multiply {
            factor: Quantity::from(x.factor),
        },
        M::Half(x) => half(x),
        M::Amount(x) => {
            use ast::ReplacementInstructionReplaceModifyQuantityChangeAmountOperation as Op;
            let amount = fixed_positive_amount(&x.amount)?;
            match x.operation {
                Op::Set => QuantityModification::Set { amount },
                Op::Add => QuantityModification::Add { amount },
                Op::Subtract => QuantityModification::Subtract { amount },
            }
        }
        _ => return Err(gap("replacement:damage:change")),
    };
    Ok(replaced(of_event, EventChange::Amount { change }))
}

/// CR 614.1a, 701.19b: "If this creature would be destroyed, regenerate it."
pub(super) fn destruction_replacement(
    r: &ast::ReplacementInstruction,
    event: &ast::ReplacementEventDestroy,
) -> Result<StaticAbility, Failure> {
    if r.occurrence != ast::EffectCreateDelayedTriggerOccurrence::Each
        || r.condition.is_some()
        || r.optional.is_some()
    {
        return Err(gap("replacement:destroy:qualifier"));
    }
    if !crate::references::names_source(&event.what) {
        return Err(gap("replacement:destroy:subject"));
    }
    let regenerated = match &*r.replace {
        ast::ReplacementInstructionReplace::Effects(result) => match result.effects.as_slice() {
            [
                ast::Sentence {
                    steps,
                    condition: None,
                    condition_kind: None,
                    condition_position: None,
                    otherwise: None,
                    bindings: None,
                    after_conditional: None,
                },
            ] => match steps.as_slice() {
                [ast::Effect::Regenerate(step)] => Some(&**step),
                _ => None,
            },
            _ => None,
        },
        _ => None,
    };
    let Some(ast::EffectRegenerate {
        optional: None,
        decided_by: None,
        starting_with: None,
        for_each: None,
        for_each_beyond: None,
        for_each_vote: None,
        duration: None,
        what,
    }) = regenerated
    else {
        return Err(gap("replacement:destroy:result"));
    };
    // The account resolves "it" only when it is the source's own
    // destruction.
    let affected = crate::references::object(what);
    if !matches!(
        affected,
        Some(crate::references::Resolved {
            entry: crate::resolution::RefEntry::Ref(row),
        }) if matches!(row.r#ref.as_ref(), crate::resolution::ResolvedRef::Source(_))
    ) {
        return Err(gap("replacement:destroy:affected"));
    }
    Ok(StaticAbility::static_regeneration())
}

/// CR 119.10, 121.6, 614.1a, 614.16: one source's gain, a loss, an
/// individual draw, a mill, or one nonzero group of counters.
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
fn quantity_replacement(
    r: &ast::ReplacementInstruction,
    by: &mut dyn Replacing,
) -> Result<Replacement, Failure> {
    use ast::ReplacementEvent as E;
    use ast::ReplacementEventCreateTokenCause as Cause;
    use ast::ReplacementInstructionReplaceModifyQuantityChangeAmountOperation as Op;
    let verb = match &*r.event {
        E::PutCounters(_) => "put-counters",
        E::Variant4(e) => e.event.as_str(),
        E::Variant9(e) if e.event == ast::ReplacementEventVariant9Event::Mill => "mill",
        E::Draw(_) => "draw",
        _ => return Err(gap("replacement")),
    };
    let reject = |what: &str| gap(&format!("replacement:{verb}:{what}"));
    let uses = by.uses(r.occurrence).ok_or_else(|| reject("qualifier"))?;
    // CR 616.1: "you may" is the affected player's, so only on your own event.
    let optional = match r.optional.as_deref() {
        None => false,
        Some(offer) if matches!(&*offer.who, ast::PlayerRef::You(_)) => true,
        Some(_) => return Err(reject("qualifier")),
    };
    let origin = |quantity: &ast::Comparison, cause| {
        if quantity.op != ast::ComparisonOp::Ge || !one(&quantity.value) {
            return Err(reject("quantity"));
        }
        Ok(match cause {
            Cause::Effect => kir::ReplacementOrigin::Effect,
            Cause::Any => kir::ReplacementOrigin::Any,
        })
    };
    use ast::ReplacementInstructionReplace as R;
    use ast::ReplacementInstructionReplaceModifyQuantityChange as M;
    let amount = |change| EventChange::Amount { change };
    let whole = matches!(verb, "gain-life" | "draw");
    let mut body = None;
    let change = match &*r.replace {
        R::ModifyQuantity(modify) => match (&*r.event, &*modify.change) {
            // "Draw two instead" replaces exactly one draw. Multiplication
            // here applies to that singleton, never the instruction count.
            (E::Draw(_), M::Amount(x))
                if x.operation == Op::Set
                    && matches!(&*x.amount, ast::Amount::Fixed(n) if n.value == 2) =>
            {
                amount(QuantityModification::Multiply { factor: 2.into() })
            }
            (E::Variant4(_), M::Amount(x))
                if whole
                    && x.operation == Op::Set
                    && matches!(&*x.amount, ast::Amount::Fixed(n) if n.value == 0) =>
            {
                EventChange::Nothing
            }
            (E::PutCounters(_), M::Half(x)) => amount(half(x)),
            (E::Variant4(_) | E::Variant9(_) | E::PutCounters(_), M::Multiply(x))
                if x.factor >= 2 =>
            {
                amount(QuantityModification::Multiply {
                    factor: Quantity::from(x.factor),
                })
            }
            (E::Variant4(_) | E::Variant9(_) | E::PutCounters(_), M::Amount(x))
                if x.operation == Op::Add =>
            {
                amount(QuantityModification::Add {
                    amount: fixed_positive_amount(&x.amount)?,
                })
            }
            (E::PutCounters(_), M::Amount(x)) if x.operation == Op::Subtract => {
                amount(QuantityModification::Subtract {
                    amount: fixed_positive_amount(&x.amount).map_err(|_| reject("change"))?,
                })
            }
            _ => return Err(reject("change")),
        },
        // CR 614.10: skipping an event replaces it with nothing.
        R::Skip(skip) if whole && skip.after.is_none() => EventChange::Nothing,
        // CR 614.6: the event never happens; the instructions do instead.
        R::Effects(result) if whole => {
            body = Some(&result.effects);
            EventChange::Nothing
        }
        _ => return Err(reject("replace")),
    };
    let event = match &*r.event {
        E::Variant4(e) => {
            let player = by.player(&e.who)?;
            match e.event {
                ast::ReplacementEventVariant4Event::GainLife => ReplacedEvent::GainLife { player },
                ast::ReplacementEventVariant4Event::LoseLife => ReplacedEvent::LoseLife { player },
            }
        }
        E::Variant9(e) => {
            // "One or more cards" is any mill.
            if !(e.quantity.as_deref())
                .is_none_or(|q| q.op == ast::ComparisonOp::Ge && one(&q.value))
            {
                return Err(reject("quantity"));
            }
            ReplacedEvent::Mill {
                player: by.player(&e.who)?,
            }
        }
        E::Draw(e) => {
            if !e
                .quantity
                .as_deref()
                .is_some_and(|q| q.op == ast::ComparisonOp::Eq && one(&q.value))
            {
                return Err(reject("quantity"));
            }
            ReplacedEvent::DrawCard {
                player: by.player(&e.who)?,
                except_first_in_draw_step: e.except.is_some(),
            }
        }
        E::PutCounters(e) => {
            let placer = e.by.as_deref().map(|who| by.player(who)).transpose();
            let placer = placer.map_err(|_| reject("by"))?;
            let on = by.recipients(&e.on).map_err(|_| reject("on"))?;
            // CR 614.12: a rule about its own source would also see that
            // source enter, which no entry reads.
            if matches!(&on.permanents, Some(scope) if scope.filter().is_none()) {
                return Err(reject("on"));
            }
            let counter = match &*e.counter {
                ast::ObjectFilterCounterConstraintsItemCounter::Any => None,
                ast::ObjectFilterCounterConstraintsItemCounter::CounterSpec(spec) => {
                    Some(object_counter_kind(&spec.r#type).map_err(|_| reject("counter_kind"))?)
                }
            };
            ReplacedEvent::PutCounters {
                counter,
                by: placer,
                on,
                origin: origin(&e.quantity, e.cause)?,
            }
        }
        _ => return Err(gap("replacement")),
    };
    let replacement = Replacement {
        optional,
        uses,
        ..Replacement::each(event, change)
    };
    let Some(sentences) = body else {
        return Ok(replacement);
    };
    by.body(replacement, sentences)
}

/// CR 111.1, 614.1a, 614.6, 614.16: "If one or more [type] tokens would be
/// created under your control, [twice that many of those tokens / that many
/// [recipe] / those tokens plus [N or that many] [recipe]] are created
/// instead", or "if you would create a [token], instead create one of each
/// [recipe]". The tokens filter names only card types and subtypes.
fn token_replacement(
    r: &ast::ReplacementInstruction,
    e: &ast::ReplacementEventCreateToken,
    by: &mut dyn Replacing,
) -> Result<Replacement, Failure> {
    use ast::ReplacementInstructionReplace as R;
    let reject = |what: &str| gap(&format!("replacement:create-token:{what}"));
    let (Some(uses), None) = (by.uses(r.occurrence), &r.optional) else {
        return Err(reject("qualifier"));
    };
    // "a [token]" is each one created; its replacement says what that one
    // becomes. "One or more" is the whole creation.
    let each = matches!(&*r.replace, R::ReplaceTokenSpecs(_));
    let (op, matching) = if each {
        (
            ast::ComparisonOp::Eq,
            ast::ReplacementEventCreateTokenMatch::EachToken,
        )
    } else {
        (
            ast::ComparisonOp::Ge,
            ast::ReplacementEventCreateTokenMatch::CreationEvent,
        )
    };
    if e.quantity.op != op || !one(&e.quantity.value) {
        return Err(reject("quantity"));
    }
    let filter = e.tokens.as_deref().ok_or_else(|| reject("event"))?;
    if e.r#match != matching
        || !matches!(e.under.as_deref(), Some(ast::PlayerRef::You(_)))
        || filter.cls != Some(ast::ObjectFilterCls::Token)
        || present_fields(filter)
            .iter()
            .any(|field| !matches!(*field, "cls" | "types" | "subtypes" | "all_of"))
    {
        return Err(reject("event"));
    }
    let mut tokens = printed_kinds(filter).ok_or_else(|| reject("event"))?;
    // "a Clue, Food, or Treasure token".
    for part in filter.all_of.iter().flatten() {
        let alternatives = part
            .any_of
            .as_deref()
            .filter(|_| present_fields(part) == ["any_of"])
            .ok_or_else(|| reject("event"))?;
        tokens.push(kir::Atom::AnyOf {
            alternatives: alternatives
                .iter()
                .map(|kind| {
                    let plain = present_fields(kind)
                        .iter()
                        .all(|field| matches!(*field, "types" | "subtypes"));
                    printed_kinds(kind).filter(|_| plain).map(kir::Pred)
                })
                .collect::<Option<_>>()
                .ok_or_else(|| reject("event"))?,
        });
    }
    let that_many = |count: &ast::Amount| matches!(count, ast::Amount::ReplacementEventQuantity(_));
    let change = match &*r.replace {
        R::ModifyQuantity(modify) => match &*modify.change {
            ast::ReplacementInstructionReplaceModifyQuantityChange::Multiply(x)
                if x.factor >= 2 =>
            {
                kir::TokenChange::Multiply {
                    factor: Quantity::from(x.factor),
                }
            }
            _ => return Err(reject("change")),
        },
        R::ReplaceTokenSpec(x) if that_many(&x.count) => kir::TokenChange::Substitute {
            recipes: vec![replacing_recipe(&x.token).map_err(|_| reject("recipe"))?],
        },
        R::ReplaceTokenSpecs(x) => kir::TokenChange::Substitute {
            recipes: x
                .tokens
                .iter()
                .map(|token| replacing_recipe(token).map_err(|_| reject("recipe")))
                .collect::<Result<_, _>>()?,
        },
        R::AugmentTokens(x) => kir::TokenChange::Augment {
            recipe: Box::new(replacing_recipe(&x.token).map_err(|_| reject("recipe"))?),
            count: if that_many(&x.count) {
                kir::TokenAugmentCount::ThatMany
            } else {
                kir::TokenAugmentCount::Fixed {
                    amount: fixed_positive_amount(&x.count).map_err(|_| reject("count"))?,
                }
            },
        },
        _ => return Err(reject("replace")),
    };
    let event = ReplacedEvent::CreateTokens {
        origin: match e.cause {
            ast::ReplacementEventCreateTokenCause::Effect => kir::ReplacementOrigin::Effect,
            ast::ReplacementEventCreateTokenCause::Any => kir::ReplacementOrigin::Any,
        },
        tokens,
    };
    Ok(Replacement {
        uses,
        ..Replacement::each(event, EventChange::Tokens { change })
    })
}

/// The card types and subtypes a filter names.
fn printed_kinds(filter: &ast::ObjectFilter) -> Option<Vec<kir::Atom>> {
    let types = filter.types.iter().flatten().map(|kind| {
        Some(kir::Atom::Type {
            kind: card_kind(kind, "token replacement").ok()?,
        })
    });
    let subtypes = filter.subtypes.iter().flatten().map(|subtype| {
        (!subtype.is_empty()).then(|| kir::Atom::Subtype {
            subtype: subtype.clone(),
        })
    });
    types.chain(subtypes).collect()
}

/// CR 111.3-111.4, 111.10: a replacing token's values, fixed as printed, or
/// a predefined token's row. How it enters is the replaced event's.
fn replacing_recipe(token: &ast::TokenSpec) -> Result<mtg_contracts::TokenRecipe, Failure> {
    match token {
        ast::TokenSpec::SpecifiedTokenSpec(spec)
            if spec.tapped.is_none()
                && spec.attacking.is_none()
                && spec.attacking_defender.is_none()
                && spec.or_planeswalker_they_control.is_none()
                && spec.blocking.is_none() =>
        {
            crate::operands::lower_token_recipe(spec, &mut |_| Err(gap("token:stat")))
        }
        ast::TokenSpec::Predefined(predefined)
            if predefined.tapped.is_none()
                && predefined.attacking.is_none()
                && predefined.attacking_defender.is_none()
                && predefined.or_planeswalker_they_control.is_none()
                && predefined.blocking.is_none() =>
        {
            mtg_contracts::PredefinedToken::from_name(predefined.predefined.as_str())
                .map(|kind| kind.recipe().clone())
                .ok_or_else(|| gap("token:predefined"))
        }
        _ => Err(gap("token")),
    }
}

/// CR 106.12a–b: the activator pays the permanent's own {T} cost. This
/// replacement watches each such activation by the static's controller.
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
pub(super) fn mana_replacement(
    r: &ast::ReplacementInstruction,
    event: &ast::ReplacementEventTapForMana,
) -> Result<StaticAbility, Failure> {
    use ast::ReplacementInstructionReplace::ModifyQuantity;
    use ast::ReplacementInstructionReplaceModifyQuantityChange::Multiply;
    let factor = match &*r.replace {
        ModifyQuantity(modify) => match &*modify.change {
            Multiply(multiply) if multiply.factor >= 2 => Quantity::from(multiply.factor),
            _ => return Err(gap("replacement:mana-noncommuting")),
        },
        _ => return Err(gap("replacement:mana-noncommuting")),
    };
    if r.occurrence != ast::EffectCreateDelayedTriggerOccurrence::Each
        || r.condition.is_some()
        || r.optional.is_some()
        || event.quantity.is_some()
        || !matches!(event.by.as_deref(), Some(ast::PlayerRef::You(_)))
        || !matches!(&*event.what, ast::ObjectRef::Filter(selection)
            if one(&selection.count)
                && selection.up_to.is_none()
                && selection.group_constraints.is_none()
                && selection.random.is_none()
                && selection.filter.cls == Some(ast::ObjectFilterCls::Permanent)
                && present_fields(&selection.filter) == ["cls"])
    {
        return Err(gap("replacement:mana-qualifier"));
    }
    Ok(replacement_rule(
        ReplacedEvent::ProduceMana,
        EventChange::Amount {
            change: QuantityModification::Multiply { factor },
        },
    ))
}
