//! Activated and mana abilities and their costs (CR 602, 605).
//!
//! CR 605.1a: an activated ability without targets that could add mana as it
//! resolves is a mana ability. Its production, costs and the instructions it
//! performs after adding mana ("riders") lower here; riders are Kernel nodes
//! that `kir::mana_rider` admits. CR 106.1, 106.7, 118.3, 119.4.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;

use mtg_contracts::mana_spend::{ManaSpendEffect, ManaSpendPermit, ManaUnitRule};

const ALL_COLORS: [Color; 5] = [Color::W, Color::U, Color::B, Color::R, Color::G];

fn fixed_amount(value: &serde_json::Value) -> Result<Quantity, Failure> {
    fixed_positive_amount(&typed(value, "amount")?)
}

/// A mana ability's costs and its two-color hybrid symbols (CR 107.4e).
pub(crate) fn lower_permanent_costs(
    costs: &[SourceCost],
    kind: CardKind,
    is_self: &dyn Fn(&str) -> bool,
) -> Result<(PermanentActivationCosts, Vec<ColorHybridSymbol>), Failure> {
    let mut hybrid = vec![];
    let mut result = PermanentActivationCosts::default();
    for cost in costs {
        match cost {
            SourceCost::RemoveCounters { .. } if result.remove_source_counters.is_none() => {
                result.remove_source_counters = Some(lower_remove_counter_cost(cost, is_self)?);
            }
            SourceCost::TapSelf {} if !result.tap => result.tap = true,
            SourceCost::Mana { symbols } if result.mana.is_none() && hybrid.is_empty() => {
                let m = activation_mana(symbols, "cost")?;
                if m.base.colored.contains(&Color::C) {
                    return Err(unsupported("cost", "colorless-specific costs excluded"));
                }
                // CR 107.3, 107.4f: a mana ability announces no X, and its
                // Phyrexian life payment is not admitted.
                if m.x {
                    return Err(unsupported("cost", "mana ability with X"));
                }
                if m.hybrid
                    .iter()
                    .any(|h| h.colors.contains(&HybridPayment::PayTwoLife))
                {
                    return Err(unsupported("cost", "mana ability with Phyrexian mana"));
                }
                hybrid = m.hybrid;
                // A cost of hybrid symbols alone has no fixed part.
                if m.base != zero_cost() || hybrid.is_empty() {
                    result.mana = Some(m.base);
                }
            }
            // CR 118.3, 119.4: a fixed positive life payment.
            SourceCost::PayLife { amount } if result.pay_life.is_none() => {
                result.pay_life = Some(fixed_amount(amount)?);
            }
            SourceCost::Sacrifice { what }
                if !result.sacrifice
                    && *what
                        == serde_json::json!({"ref":"this","noun":match kind {
                            CardKind::Artifact => "artifact",
                            CardKind::Enchantment => "enchantment",
                            CardKind::Land => "land",
                            _ => "creature",
                        }}) =>
            {
                result.sacrifice = true
            }
            _ => {
                return Err(unsupported(
                    "cost",
                    "unsupported complete permanent activation costs",
                ));
            }
        }
    }
    Ok((result, hybrid))
}

/// CR 602.1a: the cost names the source, one counter kind and a positive
/// fixed number. "Remove a counter" of any kind (CR 122.1) and a count of X
/// or "all" (CR 107.3a) reject by name.
pub(crate) fn lower_remove_counter_cost(
    cost: &SourceCost,
    is_self: &dyn Fn(&str) -> bool,
) -> Result<RemoveCounterCost, Failure> {
    let SourceCost::RemoveCounters {
        counter,
        count,
        from,
    } = cost
    else {
        return Err(unsupported("cost", "unsupported source counter removal"));
    };
    let counter = serde_json::from_value::<crate::ingest::SourceCounter>(counter.clone())
        .map_err(|_| unsupported("cost", "source counter removal of any counter kind"))?;
    let count = serde_json::from_value::<crate::ingest::Count>(count.clone())
        .map_err(|_| unsupported("cost", "source counter removal of a variable count"))?;
    if (from == &serde_json::json!({"ref":"self"})
        || from.as_object().is_some_and(|o| o.len() == 2)
            && from["ref"] == "this"
            && from["noun"].as_str().is_some_and(is_self))
        && count.amount == "fixed"
        && count.value > 0
    {
        return Ok(RemoveCounterCost {
            kind: crate::operands::object_counter_kind(&counter.r#type)?,
            amount: Quantity::from(i64::from(count.value)),
        });
    }
    Err(unsupported("cost", "unsupported source counter removal"))
}

fn zero_cost() -> ManaCost {
    ManaCost {
        generic: Quantity::zero(),
        colored: vec![],
    }
}

fn collect_bundles(
    colors: &[Color],
    remaining: u32,
    bundle: &mut Vec<Color>,
    options: &mut Vec<Vec<Color>>,
) {
    if remaining == 0 {
        options.push(bundle.clone());
        return;
    }
    for (i, &color) in colors.iter().enumerate() {
        bundle.push(color);
        collect_bundles(&colors[i..], remaining - 1, bundle, options);
        bundle.pop();
    }
}

/// CR 106.4, 608.2h: a repeated bundle of one mana type counts the set once.
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
pub(super) fn counted_mana(
    mana: &SourceMana,
    for_each: &ast::ObjectFilter,
    context: kir::Context,
) -> Result<(Color, kir::Amount), Failure> {
    if let SourceMana::Fixed { symbols } = mana
        && let Some(&color) = symbols.first()
        && symbols.iter().all(|symbol| *symbol == color)
    {
        let value = i64::try_from(symbols.len())
            .map_err(|_| unsupported("mana", "counted symbol quantity"))?;
        let amount = crate::operands::lower_for_each(
            for_each,
            &crate::ast::Amount::Fixed(Box::new(crate::ast::AmountFixed { value })),
            context,
        )?;
        return Ok((color, amount));
    }
    Err(unsupported("mana", "counted symbol bundle"))
}

/// CR 106.1a, 106.7: the complete production of the ability's one AddMana
/// step. A choice lists distinct fixed bundles. A "could produce" over anything but one land
/// controlled by "you" or "an opponent" rejects.
fn production(mana: &SourceMana, you: &PlayerSelector) -> Result<ManaProduction, Failure> {
    let unsupported_production = || unsupported("mana", "unsupported complete mana production");
    Ok(match mana {
        SourceMana::Fixed { symbols } if !symbols.is_empty() => ManaProduction::Fixed {
            symbols: symbols.clone(),
        },
        SourceMana::AnyColor { amount } if fixed_one(amount) => ManaProduction::AnyColor,
        SourceMana::ChosenColor { amount, choice }
            if *amount == serde_json::json!({"amount":"fixed","value":1})
                && *choice
                    == serde_json::json!({"choice":"chosen-value","category":"color","which":"chosen"}) =>
        {
            ManaProduction::SourceChosenColor
        }
        SourceMana::CommanderColor { amount, whose } if fixed_one(amount) && whose == you => {
            ManaProduction::CommanderColor
        }
        SourceMana::Choice { options } => {
            let mut bundles = vec![];
            for option in options {
                let SourceMana::Fixed { symbols } = option else {
                    return Err(unsupported_production());
                };
                let mut symbols = symbols.clone();
                symbols.sort();
                if symbols.is_empty() || symbols.len() > 5 || bundles.contains(&symbols) {
                    return Err(unsupported_production());
                }
                bundles.push(symbols);
            }
            if bundles.len() < 2 || bundles.len() > 128 {
                return Err(unsupported_production());
            }
            if bundles.iter().all(|bundle| bundle.len() == 1) {
                ManaProduction::Choose {
                    colors: bundles.into_iter().map(|bundle| bundle[0]).collect(),
                    amount: Quantity::from(1),
                }
            } else {
                ManaProduction::Bundles { options: bundles }
            }
        }
        SourceMana::Combination { amount, options } if options == "colors" => {
            let amount = fixed_amount(amount)?;
            match amount.to_u32() {
                Some(1) => ManaProduction::AnyColor,
                Some(n @ 2..=5) => {
                    let mut options = vec![];
                    let mut colors = ALL_COLORS;
                    colors.sort();
                    collect_bundles(&colors, n, &mut Vec::new(), &mut options);
                    ManaProduction::Bundles { options }
                }
                _ => return Err(unsupported_production()),
            }
        }
        SourceMana::AnyOneColor { amount } => ManaProduction::Choose {
            colors: ALL_COLORS.to_vec(),
            amount: fixed_amount(amount)?,
        },
        SourceMana::CouldProduce {
            amount,
            what,
            color_only,
        } if fixed_one(amount) => {
            let lands = |control: &str| {
                serde_json::json!({
                    "ref": "filter",
                    "filter": {"types": ["land"], "control": control},
                    "count": {"amount": "fixed", "value": 1}
                })
            };
            let controller = if *what == lands("you") {
                ManaLandController::You
            } else if *what == lands("opponent") {
                ManaLandController::Opponents
            } else {
                return Err(unsupported("mana", "could-produce source set"));
            };
            ManaProduction::LandsCouldProduce {
                controller,
                colors_only: *color_only,
            }
        }
        _ => return Err(unsupported_production()),
    })
}

/// CR 605.1a, 605.3b: an instruction after the AddMana step. The admitted
/// rows read only the ability's source and controller: "[this] deals N
/// damage to you" (CR 120.3a) and "you gain N life" (CR 119.3).
fn rider(effect: &ast::Effect, is_self: &dyn Fn(&str) -> bool) -> Result<kir::Node, Failure> {
    let controller = || kir::Ref::controller(Context::Activated);
    let node = match effect {
        ast::Effect::Damage(_) | ast::Effect::Variant99(_) => {
            if let ast::Effect::Damage(damage) = effect
                && let ast::EffectDamage {
                    optional: None,
                    decided_by: None,
                    starting_with: None,
                    for_each: None,
                    for_each_beyond: None,
                    for_each_vote: None,
                    duration: None,
                    source,
                    amount,
                    to,
                    unpreventable: None,
                    excess_to: None,
                    excess_condition: None,
                } = damage.as_ref()
                && match source.as_ref() {
                    ast::ObjectRef::This(this) => is_self(&this.noun),
                    ast::ObjectRef::SelfObject(_) => true,
                    _ => false,
                }
                && matches!(to.as_ref(), ast::DamageTarget::Player(to) if matches!(to.r#ref.as_ref(), ast::PlayerRef::You(_)))
            {
                return Ok(kir::Node::Do(Verb::Damage {
                    source: kir::Ref::Source,
                    to: kir::DamageTo::Ref { who: controller() },
                    amount: Amount::Fixed {
                        value: fixed_positive_amount(amount)?,
                    },
                }));
            }
            let ast::Effect::Variant99(life) = effect else {
                return Err(unsupported("mana", "unsupported mana ability rider"));
            };
            let ast::EffectVariant99 {
                optional: None,
                decided_by: None,
                starting_with: None,
                for_each: None,
                for_each_beyond: None,
                for_each_vote: None,
                duration: None,
                effect: ast::ReplacementEventVariant4Event::GainLife,
                who,
                amount,
            } = life.as_ref()
            else {
                return Err(unsupported("mana", "unsupported mana ability rider"));
            };
            if !matches!(who.as_ref(), ast::PlayerRef::You(_)) {
                return Err(unsupported("mana", "unsupported mana ability rider"));
            }
            kir::Node::Do(Verb::GainLife {
                player: PlayerExpr::you(Context::Activated),
                amount: kir::Amount::Fixed {
                    value: fixed_positive_amount(amount)?,
                },
            })
        }
        _ => return Err(unsupported("mana", "unsupported mana ability rider")),
    };
    kir::mana_rider(&node).map_err(|e| unsupported("mana", format!("mana ability rider: {e}")))?;
    Ok(node)
}

// CR 106.6: only exact, whole spending predicates and riders lower.
pub(crate) fn lower_spend_restriction(
    restriction: Option<&serde_json::Value>,
    riders: Option<&serde_json::Value>,
) -> Result<Option<ManaSpendRestriction>, Failure> {
    use ManaSpendRestriction as R;
    use serde_json::json;
    let only = |uses| json!({"restriction": "only", "uses": uses});
    let cast = |filter| json!({"use": "cast", "filter": filter});
    let activated = |source| json!({"use": "activate", "source": source});
    let restriction_matches = |uses| restriction == Some(&only(uses));
    let artifact = json!({"types": ["artifact"]});
    let artifact_spell = json!({"types": ["artifact"], "cls": "spell"});
    let legendary = json!({"supertypes": ["legendary"], "cls": "spell"});
    let instant_or_sorcery = json!({"allOf": [{"anyOf": [{"types":["instant"]}, {"types":["sorcery"]}]}], "cls":"spell"});
    let cant_counter = |uses| {
        json!([{
            "rider":"effect", "mana":"that", "spentOn":uses,
            "effects":[{"steps":[{"effect":"cant","what":{"ref":"that","filter":{"cls":"spell"}},"action":"be-countered"}]}]
        }])
    };
    // CR 607.2d, 106.6: bind the printed choice when the mana is produced,
    // then evaluate its permission and any rider at that exact payment.
    let chosen_filter = |cls| {
        json!({"types":["creature"],"cls":cls,
        "chosenType":{"choice":"chosen-type"}})
    };
    let chosen_spell = json!([cast(chosen_filter("spell"))]);
    let chosen_spell_or_ability = json!([
        cast(chosen_filter("spell")),
        activated(chosen_filter("source"))
    ]);
    let chosen = |ability_sources, on_spend| R::CreatureType {
        selection: mtg_contracts::mana_spend::CreatureTypeSpend::SourceChoice,
        ability_sources,
        on_spend,
    };
    if let Some(riders) = riders {
        let uses = json!([cast(legendary)]);
        return if restriction_matches(uses.clone()) && *riders == cant_counter(uses) {
            Ok(Some(R::LegendarySpellUncounterable))
        } else if restriction_matches(chosen_spell.clone()) && *riders == cant_counter(chosen_spell)
        {
            Ok(Some(chosen(
                false,
                Some(mtg_contracts::mana_spend::ManaSpendRider::UncounterableSpell),
            )))
        } else if restriction.is_none()
            && *riders == cant_counter(json!([cast(instant_or_sorcery)]))
        {
            Ok(Some(R::InstantOrSorceryUncounterable))
        } else {
            Err(unsupported("mana", "unsupported spend-time rider"))
        };
    }
    if restriction.is_none() {
        return Ok(None);
    }
    if restriction_matches(chosen_spell) {
        return Ok(Some(chosen(false, None)));
    }
    if restriction_matches(chosen_spell_or_ability) {
        return Ok(Some(chosen(true, None)));
    }
    if restriction_matches(json!([{"use":"activate"}])) {
        return Ok(Some(R::ActivatedAbility));
    }
    if restriction_matches(json!([cast(artifact_spell), activated(artifact.clone())])) {
        return Ok(Some(R::ArtifactSpellOrArtifactAbility));
    }
    if restriction_matches(json!([activated(artifact)])) {
        return Ok(Some(R::ArtifactAbility));
    }
    if restriction_matches(json!([cast(json!({"colorless":true,"cls":"spell"}))])) {
        return Ok(Some(R::ColorlessSpell));
    }
    if restriction_matches(json!([
        cast(json!({"colorless":true,"subtypes":["Eldrazi"],"cls":"spell"})),
        activated(json!({"colorless":true,"subtypes":["Eldrazi"]}))
    ])) {
        return Ok(Some(R::ColorlessEldraziSpellOrAbility));
    }
    for (name, kind) in [
        ("creature", CardKind::Creature),
        ("artifact", CardKind::Artifact),
        ("enchantment", CardKind::Enchantment),
        ("instant", CardKind::Instant),
        ("sorcery", CardKind::Sorcery),
    ] {
        if restriction_matches(json!([cast(json!({"types":[name],"cls":"spell"}))])) {
            return Ok(Some(R::SpellType { kind }));
        }
    }
    Err(unsupported("mana", "unsupported spend restriction"))
}

fn lower_spend_rule(
    restriction: Option<&ast::ManaSpendingRestriction>,
    riders: Option<&[ast::ManaSpendingRider]>,
) -> Result<Option<ManaUnitRule>, Failure> {
    let permit = match restriction {
        None if riders.is_none() => return Ok(None),
        None => vec![
            ManaSpendPermit::Spell {
                filter: Pred::default(),
            },
            ManaSpendPermit::Activation {
                source: Pred::default(),
                battlefield: false,
            },
            ManaSpendPermit::Resolution {},
        ],
        Some(restriction)
            if restriction.restriction == ast::ManaSpendingRestrictionRestriction::Only =>
        {
            restriction
                .uses
                .iter()
                .map(spend_purchase)
                .collect::<Result<_, _>>()?
        }
        Some(_) => return Err(unsupported("mana", "unsupported spend restriction")),
    };
    let on_spend = match riders {
        None => None,
        Some([ast::ManaSpendingRider::Effect(rider)])
            if rider.mana == ast::ManaSpendingRiderEffectMana::That
                && archived(&rider.effects)
                    == serde_json::json!([{"steps":[{"effect":"cant",
                        "what":{"ref":"that","filter":{"cls":"spell"}},
                        "action":"be-countered"}]}]) =>
        {
            let [purchase] = rider.spent_on.as_slice() else {
                return Err(unsupported("mana", "unsupported spend-time rider"));
            };
            let ManaSpendPermit::Spell { filter } = spend_purchase(purchase)? else {
                return Err(unsupported("mana", "unsupported spend-time rider"));
            };
            Some(ManaSpendEffect::CannotBeCountered { spell: filter })
        }
        Some(_) => return Err(unsupported("mana", "unsupported spend-time rider")),
    };
    let rule = ManaUnitRule::new(permit, on_spend);
    if !rule.valid_production() {
        return Err(unsupported("mana", "unsupported spend predicate"));
    }
    Ok(Some(rule))
}

fn spend_purchase(purchase: &ast::ManaSpendingUse) -> Result<ManaSpendPermit, Failure> {
    use ast::{ManaSpendingUse, ObjectFilterCls};
    match purchase {
        ManaSpendingUse::Cast(cast)
            if cast.from.is_none()
                && matches!(cast.filter.cls, None | Some(ObjectFilterCls::Spell)) =>
        {
            let mut filter = cast.filter.as_ref().clone();
            filter.cls = None;
            Ok(ManaSpendPermit::Spell {
                filter: spend_filter(filter, kir::Context::Spell)?,
            })
        }
        ManaSpendingUse::Activate(activate) if activate.ability_keyword.is_none() => {
            let Some(source) = activate.source.as_deref() else {
                return Ok(ManaSpendPermit::Activation {
                    source: Pred::default(),
                    battlefield: false,
                });
            };
            let mut source = source.clone();
            let battlefield = match source.cls.take() {
                // CR 109.2: a bare type or subtype denotes a permanent.
                None | Some(ObjectFilterCls::Permanent) => true,
                // CR 113.7: a source of an ability can be in any zone.
                Some(ObjectFilterCls::Source) => false,
                _ => return Err(unsupported("mana", "unsupported spend source class")),
            };
            Ok(ManaSpendPermit::Activation {
                source: spend_filter(source, kir::Context::Activated)?,
                battlefield,
            })
        }
        _ => Err(unsupported("mana", "unsupported spend purchase")),
    }
}

fn spend_filter(mut filter: ast::ObjectFilter, context: kir::Context) -> Result<Pred, Failure> {
    if filter.cls.is_some() {
        return Err(unsupported("mana", "class in spend predicate group"));
    }
    let chosen_type = filter.chosen_type.take();
    let all_of = filter.all_of.take();
    let any_of = filter.any_of.take();
    let mut pred = crate::operands::lower_filter(&filter, context)?;
    if let Some(all_of) = all_of {
        match crate::operands::type_alternatives(&all_of, "spend") {
            Ok(kinds) => pred.0.push(Atom::AnyType { kinds }),
            Err(_) if !all_of.is_empty() => {
                for group in all_of {
                    let group = spend_filter(group, context)?;
                    if group.is_empty() {
                        return Err(unsupported("mana", "empty spend predicate conjunct"));
                    }
                    pred.0.extend(group.0);
                }
            }
            Err(error) => return Err(error),
        }
    }
    if let Some(any_of) = any_of {
        if any_of.len() < 2 {
            return Err(unsupported("mana", "spend predicate alternatives"));
        }
        let alternatives: Vec<_> = any_of
            .into_iter()
            .map(|filter| spend_filter(filter, context))
            .collect::<Result<_, _>>()?;
        if alternatives.iter().any(Pred::is_empty) {
            return Err(unsupported("mana", "empty spend predicate alternative"));
        }
        pred.0.push(Atom::AnyOf { alternatives });
    }
    if let Some(chosen) = chosen_type {
        if chosen.kind.is_some()
            || !pred.0.contains(&Atom::Type {
                kind: CardKind::Creature,
            })
        {
            return Err(unsupported("mana", "unsupported choice in spend predicate"));
        }
        pred.0.push(Atom::SourceChosenCreatureType {});
    }
    Ok(pred)
}

#[cfg(test)]
mod spending_tests {
    use super::*;
    use serde_json::json;

    fn lower(uses: serde_json::Value) -> Result<Option<ManaUnitRule>, Failure> {
        let restriction = typed(&json!({"restriction": "only", "uses": uses}), "restriction")?;
        lower_spend_rule(Some(&restriction), None)
    }

    #[test]
    fn purchase_filters_prove_their_characteristics_and_scope() {
        let rule = lower(json!([
            {"use": "cast", "filter": {"cls": "spell", "allOf": [{"anyOf": [
                {"subtypes": ["Dwarf"]}, {"subtypes": ["Equipment"]}, {"subtypes": ["Saga"]}
            ]}]}},
            {"use": "activate", "source": {"types": ["artifact"]}}
        ]))
        .unwrap()
        .unwrap();
        assert!(matches!(
            rule.permit.as_slice(),
            [
                ManaSpendPermit::Spell { filter: Pred(atoms) },
                ManaSpendPermit::Activation { battlefield: true, .. },
            ] if matches!(atoms.as_slice(), [Atom::AnyOf { alternatives }] if alternatives.len() == 3)
        ));
        for uses in [
            json!([{"use": "activate", "abilityKeyword": "equip"}]),
            json!([{"use": "cast", "filter": {"status": ["tapped"]}}]),
            json!([{"use": "cast", "filter": {"cls": "card"}}]),
        ] {
            assert!(lower(uses).is_err());
        }
    }
}

pub(crate) fn lower_mana_ability(
    costs: &[SourceCost],
    effects: &[Sentence],
    restriction: Option<&SourceActivationRestriction>,
    block: usize,
    kind: CardKind,
    is_self: &dyn Fn(&str) -> bool,
) -> Result<Option<ManaAbility>, Failure> {
    if !effects
        .iter()
        .flat_map(|s| &s.steps)
        .any(|s| matches!(s, ast::Effect::AddMana(_)))
    {
        return Ok(None);
    }
    if effects
        .iter()
        .any(|s| !s.bindings.is_empty() || s.condition.is_some() || s.condition_kind.is_some())
    {
        return Err(unsupported(
            "bindings",
            "bindings outside spell instructions",
        ));
    }
    let mut steps = effects.iter().flat_map(|s| &s.steps).peekable();
    let you = PlayerSelector {
        player: "you".into(),
        selection_id: None,
        of: None,
    };
    // "Choose a color" by the controller, with nothing else printed.
    let chose_color = matches!(steps.peek(), Some(choice @ ast::Effect::Color(color))
        if choice.unread(&["category", "who"]).is_none()
            && matches!(*color.who, ast::PlayerRef::You(_)));
    if chose_color {
        steps.next();
    }
    // CR 608.2c: the mana is added first, then the riders in printed order.
    let Some(add @ ast::Effect::AddMana(added)) = steps.next() else {
        return Err(unsupported("mana", "extra mana steps"));
    };
    super::verbs::reads_only(add, &["who", "mana", "forEach", "restriction", "riders"])?;
    let mana: SourceMana = super::verbs::narrow(&added.mana, "add-mana", "mana")?;
    let for_each = added.for_each.as_deref();
    if !matches!(*added.who, ast::PlayerRef::You(_)) {
        return Err(unsupported("mana", "unsupported mana recipient"));
    }
    let production = if chose_color {
        use serde_json::json;
        let chosen = json!({"choice":"chosen-value","category":"color","which":"chosen"});
        match &mana {
            SourceMana::ChosenColor { amount, choice }
                if for_each.is_none()
                    && *choice == chosen
                    && *amount
                        == json!({"amount":"devotion","who":{"player":"you"},"colors":chosen})
                    && effects.len() == 2
                    && effects.iter().all(|sentence| sentence.steps.len() == 1) =>
            {
                ManaProduction::ChooseDevotion {}
            }
            _ => return Err(unsupported("mana", "chosen color devotion")),
        }
    } else if let Some(for_each) = for_each {
        let (color, amount) = counted_mana(&mana, for_each, kir::Context::Activated)?;
        let (factor, count) = match amount {
            kir::Amount::Times { factor, of } => (factor, *of),
            count => (Quantity::from(1), count),
        };
        let kir::Amount::Count {
            set: kir::SetExpr::Matching { zone, filter },
        } = count
        else {
            return Err(unsupported("mana", "counted ability amount"));
        };
        ManaProduction::Counted {
            color,
            zone,
            factor,
            filter,
        }
    } else {
        production(&mana, &you)?
    };
    let spend_restriction = lower_spend_restriction(
        added.restriction.as_deref().map(archived).as_ref(),
        added.riders.as_ref().map(archived).as_ref(),
    )?;
    debug_assert_eq!(
        lower_spend_rule(added.restriction.as_deref(), added.riders.as_deref())
            .expect("admitted mana spending has a typed rule"),
        spend_restriction.map(ManaSpendRestriction::unit_rule),
    );
    let riders = steps
        .map(|step| {
            if matches!(step, ast::Effect::AddMana(_)) {
                Err(unsupported("mana", "extra mana steps"))
            } else {
                rider(step, is_self)
            }
        })
        .collect::<Result<Vec<_>, _>>()?;
    // CR 118.3, 302.6, 605.3a: the written tap and tap symbol form one
    // chosen-object cost. Its tap symbol belongs to the source alone.
    let (costs, chosen_cost, hybrid_mana) =
        if let [SourceCost::TapSelf {}, cost @ SourceCost::TapObjects { .. }] = costs {
            let mut chosen = crate::compose::lower_chosen_object_cost(cost)?;
            chosen.tap_source = true;
            (PermanentActivationCosts::default(), Some(chosen), vec![])
        } else {
            let (costs, hybrid) = lower_permanent_costs(costs, kind, is_self)?;
            (costs, None, hybrid)
        };
    if !costs.tap && costs.remove_source_counters.is_some() {
        if costs.mana.is_some()
            || !hybrid_mana.is_empty()
            || costs.sacrifice
            || costs.pay_life.is_some()
            || restriction.is_none()
            || !riders.is_empty()
            || !matches!(&production, ManaProduction::Fixed { symbols } if !symbols.is_empty())
        {
            return Err(unsupported(
                "mana",
                "unsupported counter-removal mana shape",
            ));
        }
    } else if !(costs.tap || chosen_cost.is_some()) || restriction.is_some() {
        return Err(unsupported("mana", "unsupported mana cost/restriction"));
    }
    // A rider of a sacrificed source would read last-known information the
    // mana executor does not keep.
    if costs.sacrifice && !riders.is_empty() {
        return Err(unsupported("mana", "rider on a sacrificed mana source"));
    }
    Ok(Some(ManaAbility {
        restriction: restriction.map(|_| ManaActivationRestriction::OnceEachTurn),
        condition: None,
        costs,
        chosen_cost,
        hybrid_mana,
        production,
        spend_restriction,
        riders,
        source_block: source_block(block)?,
    }))
}
