use super::*;
use crate::references::{Copied, copied};

/// CR 201.2a, 205.2a, 205.3m, 105.2c: compare one characteristic with that of
/// other objects, which `resolve` names. Resolve the original node before
/// lowering the copy.
pub(crate) fn shared_value(
    printed: &ast::ObjectFilter,
    plain: &mut ast::ObjectFilter,
    resolve: impl FnOnce(&ast::CharacteristicOperand) -> Result<SetExpr, Failure>,
) -> Result<Option<Atom>, Failure> {
    let Some(relations) = &printed.characteristic_relations else {
        return Ok(None);
    };
    let fail = || operand("filter", "characteristic_relations");
    let [ast::CharacteristicRelation::SharedValue(shared)] = relations.as_slice() else {
        return Err(fail());
    };
    if shared.among.is_some() {
        return Err(fail());
    }
    let characteristic = match shared.characteristic {
        ast::SharedCharacteristic::Name => kir::SharedCharacteristic::Name,
        ast::SharedCharacteristic::Color => kir::SharedCharacteristic::Color,
        ast::SharedCharacteristic::CreatureType => kir::SharedCharacteristic::CreatureType,
        ast::SharedCharacteristic::CardType => kir::SharedCharacteristic::CardType,
        _ => return Err(fail()),
    };
    plain.characteristic_relations = None;
    Ok(Some(Atom::SharesValue {
        characteristic,
        set: resolve(&shared.with)?,
    }))
}

/// [`shared_value`] with an object named where no instruction binds one.
pub(super) fn shared_with_one(
    printed: &ast::ObjectFilter,
    plain: &mut ast::ObjectFilter,
) -> Result<Option<Atom>, Failure> {
    shared_value(printed, plain, |with| {
        let object = super::filters::standing_object(compared_object(with)?)?;
        Ok(SetExpr::One { object })
    })
}

/// The one object a printed comparison names.
pub(crate) fn compared_object(
    with: &ast::CharacteristicOperand,
) -> Result<&ast::ObjectRef, Failure> {
    if let ast::CharacteristicOperand::Object(object) = with
        && let ast::CharacteristicOperandObjectWhat::ObjectRef(what) = object.what.as_ref()
    {
        Ok(what)
    } else {
        Err(operand("filter", "characteristic_relations"))
    }
}

/// CR 608.2h: "with lesser power", "with equal or lesser mana value": compared
/// with `than`, the one object the sentence is about.
pub(crate) fn implied_comparison(
    filter: &ast::ObjectFilter,
    than: Option<&Ref>,
) -> Result<Option<Atom>, Failure> {
    use ast::ObjectFilterImplicitComparisonAttribute as Attribute;
    use ast::ObjectFilterImplicitComparisonOp as Op;
    let Some(implied) = filter.implicit_comparison.as_deref() else {
        return Ok(None);
    };
    let object = than
        .cloned()
        .ok_or_else(|| operand("filter", "implicit_comparison"))?;
    let stat = |stat| kir::Amount::StatOf {
        object: object.clone(),
        stat,
    };
    let (cmp, by) = match implied.op {
        Op::Gt => (kir::Cmp::AtLeast, 1),
        Op::Ge => (kir::Cmp::AtLeast, 0),
        Op::Lt => (kir::Cmp::AtMost, 1),
        Op::Le => (kir::Cmp::AtMost, 0),
    };
    let bound = |of| match (cmp, by) {
        (_, 0) => stat(of),
        (kir::Cmp::AtLeast, _) => kir::Amount::Sum {
            terms: vec![stat(of), kir::Amount::fixed(by)],
        },
        _ => kir::Amount::Difference {
            minuend: Box::new(stat(of)),
            subtrahend: Box::new(kir::Amount::fixed(by)),
        },
    };
    Ok(Some(match implied.attribute {
        Attribute::Power => Atom::Power {
            cmp,
            value: bound(kir::Stat::Power),
            base: false,
        },
        Attribute::Toughness => Atom::Toughness {
            cmp,
            value: bound(kir::Stat::Toughness),
            base: false,
        },
        Attribute::ManaValue => Atom::ManaValue {
            cmp,
            value: bound(kir::Stat::ManaValue),
        },
    }))
}

/// CR 301.5, 303.4: "equipped/enchanted [noun]", the object this Equipment
/// or Aura is attached to, of the printed card type or land type ("permanent" names
/// none, CR 110.1). A card type with no "card" or zone names a permanent
/// (CR 109.2), so the host is always on the battlefield and "is put into a
/// graveyard" is exactly its death. The words can name whatever the source
/// is attached to (CR 301.5f, 303.4m); this accepts only the word matching
/// what the source attaches as, and rejects the rest.
pub(crate) fn attached_host(
    card: &crate::compose::Card<'_>,
    host: &ast::ObjectRefVariant29,
) -> Result<Pred, Failure> {
    // The executable tier admits an Equipment only as its sole subtype
    // (contracts `tiers/executes.rs`); a multi-subtype source waits there.
    if !card.attaches_as(host.r#ref) {
        if card.attaches_among_others(host.r#ref) {
            return Err(unsupported("trigger.what", "host_with_other_subtypes"));
        }
        return Err(unsupported("trigger.what", "host_without_attachment"));
    }
    let mut pred = Pred(vec![Atom::Is {
        object: Ref::AttachedTo,
    }]);
    if host.noun != "permanent" {
        // CR 205.3i: "enchanted Forest" names a land type, archived in
        // lower case.
        pred.0.push(match kir::land_subtype_named(&host.noun) {
            Some(subtype) => Atom::Subtype {
                subtype: subtype.to_owned(),
            },
            None => Atom::Type {
                kind: card_kind(&host.noun, "trigger.what.host")?,
            },
        });
    }
    Ok(pred)
}

pub(crate) fn lower_damage_subject(
    card: &crate::compose::Card<'_>,
    what: &Subject<'_>,
    combat_to_opponent: bool,
) -> Result<Pred, Failure> {
    match *what {
        Subject::Source => Ok(Pred::source()),
        Subject::Host(host) => attached_host(card, host),
        Subject::Filter(filter, 1)
            if strings(&filter.types).iter().any(|t| t == "creature")
                && filter.properties.is_none() =>
        {
            // CR 603.2: the opponent restriction is on the recipient.
            if combat_to_opponent
                && present_fields(filter) == ["types"]
                && strings(&filter.types) == ["creature"]
            {
                return lower_type_predicate(filter);
            }
            // CR 109.5: a creature "you control" deals the damage.
            if filter.control != Some(ast::ObjectFilterControl::You) {
                return Err(unsupported(
                    "trigger.what.filter.control",
                    "unsupported damage source controller",
                ));
            }
            let mut pred = lower_type_predicate(filter)?;
            pred.0.push(Atom::ControlledBy {
                player: PlayerExpr::you(Context::Triggered),
            });
            Ok(pred)
        }
        _ => Err(unsupported(
            "trigger.what",
            "unsupported complete creature damage source/cardinality",
        )),
    }
}

/// The type tree of a printed event filter before it becomes a [`Pred`]:
/// fields conjunctive, `allOf` conjunctive and `anyOf` disjunctive
/// (packages/oracle-parser/src/ast.ts ObjectFilter; CR 205.2b).
enum TypeTerm {
    /// The empty conjunction: any object.
    Any,
    Type(CardKind),
    NotType(CardKind),
    All(Vec<TypeTerm>),
    AnyOf(Vec<TypeTerm>),
}

impl TypeTerm {
    /// The structural bound of a printed type predicate: depth 8 and 32
    /// terms in all.
    fn bounded(&self) -> bool {
        fn visit(t: &TypeTerm, depth: usize, remaining: &mut usize) -> bool {
            if depth > 8 || *remaining == 0 {
                return false;
            }
            *remaining -= 1;
            match t {
                TypeTerm::All(terms) | TypeTerm::AnyOf(terms) => {
                    !terms.is_empty() && terms.iter().all(|t| visit(t, depth + 1, remaining))
                }
                _ => true,
            }
        }
        visit(self, 0, &mut 32)
    }

    fn atoms(self, out: &mut Vec<Atom>) {
        match self {
            Self::Any => {}
            Self::Type(kind) => out.push(Atom::Type { kind }),
            Self::NotType(kind) => out.push(Atom::NotType { kind }),
            Self::All(terms) => terms.into_iter().for_each(|t| t.atoms(out)),
            Self::AnyOf(terms) => out.push(Atom::AnyOf {
                alternatives: terms
                    .into_iter()
                    .map(|t| {
                        let mut alternative = vec![];
                        t.atoms(&mut alternative);
                        Pred(alternative)
                    })
                    .collect(),
            }),
        }
    }
}

/// CR 205.2b: the type terms of an attack or damage subject.
fn lower_type_predicate(f: &ast::ObjectFilter) -> Result<Pred, Failure> {
    let term = type_term(f, 0)?;
    if !term.bounded() {
        return Err(unsupported(
            "trigger.what",
            "type predicate structural bound",
        ));
    }
    let mut atoms = vec![];
    term.atoms(&mut atoms);
    Ok(Pred(atoms))
}

/// The type tree of one filter.
fn type_term(f: &ast::ObjectFilter, depth: usize) -> Result<TypeTerm, Failure> {
    if depth > 8 || f.cls.is_some() {
        return Err(unsupported("trigger.what", "unsupported spell class/depth"));
    }
    if f.colors.is_some() {
        return Err(unsupported(
            "trigger.what.colors",
            "expected one standalone spell color",
        ));
    }
    let kind = |s: &str| match s {
        "creature" => Ok(CardKind::Creature),
        "kindred" => Ok(CardKind::Kindred),
        "artifact" => Ok(CardKind::Artifact),
        "enchantment" => Ok(CardKind::Enchantment),
        "instant" => Ok(CardKind::Instant),
        "sorcery" => Ok(CardKind::Sorcery),
        "land" => Ok(CardKind::Land),
        _ => Err(unsupported("trigger.what.types", "unsupported spell type")),
    };
    let mut terms = vec![];
    if f.subtypes.is_some() {
        return Err(unsupported(
            "trigger.what.subtypes",
            "unsupported spell subtype",
        ));
    }
    for (values, negative) in [(&f.types, false), (&f.non_types, true)] {
        if let Some(values) = values {
            if values.is_empty() {
                return Err(unsupported("trigger.what", "empty type predicate"));
            }
            for t in values {
                let kind = kind(t)?;
                terms.push(if negative {
                    TypeTerm::NotType(kind)
                } else {
                    TypeTerm::Type(kind)
                });
            }
        }
    }
    for (children, disjunction) in [(&f.all_of, false), (&f.any_of, true)] {
        if let Some(children) = children {
            if children.is_empty() {
                return Err(unsupported("trigger.what", "empty boolean predicate"));
            }
            let children = children
                .iter()
                .map(|c| type_term(c, depth + 1))
                .collect::<Result<Vec<_>, _>>()?;
            terms.push(if disjunction {
                TypeTerm::AnyOf(children)
            } else {
                TypeTerm::All(children)
            });
        }
    }
    Ok(match terms.len() {
        0 => TypeTerm::Any,
        1 => terms.remove(0),
        _ => TypeTerm::All(terms),
    })
}

/// CR 508.3a: the attacking creature an attack event names: this creature
/// or a typed creature by its controller's relation to "you".
pub(crate) fn lower_attack_subject(
    card: &crate::compose::Card<'_>,
    what: &Subject<'_>,
) -> Result<Pred, Failure> {
    match *what {
        Subject::Source => Ok(Pred::source()),
        Subject::Host(host) => attached_host(card, host),
        Subject::Filter(filter, 1) => {
            let controller = match filter.control {
                None => None,
                Some(ast::ObjectFilterControl::You) => Some(PlayerExpr::you(Context::Triggered)),
                Some(ast::ObjectFilterControl::Opponent) => {
                    Some(PlayerExpr::opponents(Context::Triggered))
                }
                _ => {
                    return Err(unsupported(
                        "trigger.what.filter.control",
                        "unsupported attacker controller",
                    ));
                }
            };
            let mut pred = lower_type_predicate(filter)?;
            if let Some(player) = controller {
                pred.0.push(Atom::ControlledBy { player });
            }
            Ok(pred)
        }
        _ => Err(unsupported(
            "trigger.what",
            "unsupported complete attacker subject/cardinality",
        )),
    }
}

/// The filter fields one trigger row reads (CR 205.2b, 601.2i). A filter
/// printing any other field is outside the row.
#[derive(Clone, Copy)]
pub(crate) enum Shape {
    /// An event object: required types, control, "other", nontoken,
    /// excluded subtypes and one fixed property comparison.
    Event,
    /// A damage source: required types, control, excluded types, nested
    /// type terms and properties.
    Damage,
    /// An attacker: types, control, excluded types and nested type terms.
    Attacker,
}

impl Shape {
    pub(crate) fn holds(self, filter: &ast::ObjectFilter) -> bool {
        let allowed: &[&str] = match self {
            Self::Event => &[
                "properties",
                "other",
                "types",
                "control",
                "non_token",
                "non_subtypes",
            ],
            Self::Damage => &[
                "types",
                "non_types",
                "all_of",
                "any_of",
                "control",
                "properties",
            ],
            Self::Attacker => &["types", "non_types", "all_of", "any_of", "control"],
        };
        present_fields(filter)
            .iter()
            .all(|field| allowed.contains(field))
            && match self {
                Self::Event => {
                    filter.types.is_some()
                        && filter.properties.as_deref().is_none_or(|properties| {
                            matches!(properties, [property]
                                if fixed_count(&property.comparison.value).is_some())
                        })
                }
                Self::Damage => filter.types.is_some() && nested_type_terms(filter),
                Self::Attacker => nested_type_terms(filter),
            }
    }
}

/// Every `allOf` and `anyOf` child prints only type and color terms.
fn nested_type_terms(filter: &ast::ObjectFilter) -> bool {
    filter
        .all_of
        .iter()
        .chain(&filter.any_of)
        .flatten()
        .all(type_terms_only)
}

/// A cast or sacrifice trigger's object filter, whose generated type
/// repeats `ast::ObjectFilter` field for field (CR 601.2i, 701.21a). Both
/// struct patterns are exhaustive, so a field either schema gains fails to
/// compile here until it is moved.
pub(crate) fn cast_object(what: &ast::TriggerCastWhatObjectFilter) -> Copied<ast::ObjectFilter> {
    macro_rules! twin {
        ($($field:ident),* $(,)?) => {{
            let ast::TriggerCastWhatObjectFilter { $($field),* } = what.clone();
            ast::ObjectFilter { $($field),* }
        }};
    }
    let copy = twin!(
        characteristic_relations,
        all_of,
        damage_history,
        zone_change_history,
        any_of,
        none_of,
        types,
        non_types,
        cls,
        ability_kind,
        mana_ability,
        tap_in_cost,
        loyalty_ability,
        tap_symbol_in_cost,
        ability_keyword,
        ability_source,
        attached_to,
        has_attached,
        blocking,
        blocked_by,
        attacking,
        permanent,
        commander,
        non_commander,
        ring_bearer,
        sticker,
        subtypes,
        non_subtypes,
        supertypes,
        non_supertypes,
        colors,
        non_colors,
        colorless,
        multicolored,
        monocolored,
        non_token,
        status,
        non_status,
        combat_history,
        other,
        other_than,
        kicked,
        mana_cost_contains,
        adventure,
        control,
        controlled_by,
        controller_matches,
        cast,
        cast_for_keyword_cost,
        not_cast_this_way,
        name,
        not_name,
        chosen_type,
        not_chosen_type,
        chosen_color,
        value_of_choice,
        chosen_name,
        own,
        parity,
        owned_by,
        zone,
        outside_game,
        drafted_not_in_deck,
        outside_zone,
        properties,
        implicit_comparison,
        implicit_same_controller,
        targets,
        targets_only,
        single_target,
        or_player,
        or_opponent,
        with_ability,
        without_ability,
        has_abilities,
        counter_constraints,
        relation,
        from_among,
    );
    copied(what, copy)
}

/// A filter of class, type, subtype and color terms only, nested to any
/// depth (CR 205.2b).
fn type_terms_only(filter: &ast::ObjectFilter) -> bool {
    const TERMS: [&str; 7] = [
        "subtypes",
        "colors",
        "cls",
        "types",
        "non_types",
        "all_of",
        "any_of",
    ];
    present_fields(filter)
        .iter()
        .all(|field| TERMS.contains(field))
        && nested_type_terms(filter)
}

/// The object one typed trigger row reads: the object an Equipment or
/// Aura is attached to (CR 301.5, 303.4), the source the account names
/// (CR 201.5, 700.7), or one filter with a fixed count.
#[derive(Clone, Copy)]
pub(crate) enum Subject<'a> {
    Host(&'a ast::ObjectRefVariant29),
    Source,
    Filter(&'a ast::ObjectFilter, u32),
}

impl<'a> Subject<'a> {
    /// The subject `what` names, when its filter prints only `shape`'s
    /// fields.
    pub(crate) fn of(what: &'a ast::ObjectRef, shape: Shape) -> Option<Self> {
        match what {
            ast::ObjectRef::This(_) => {
                crate::references::names_source(what).then_some(Self::Source)
            }
            ast::ObjectRef::Variant29(host) => Some(Self::Host(host)),
            ast::ObjectRef::Filter(one)
                if one.up_to.is_none()
                    && one.group_constraints.is_none()
                    && one.random.is_none() =>
            {
                let count = fixed_count(&one.count)?;
                shape
                    .holds(&one.filter)
                    .then_some(Self::Filter(&one.filter, count))
            }
            _ => None,
        }
    }
}

pub(crate) fn is_other_creature(subject: &Subject<'_>) -> bool {
    matches!(subject, Subject::Filter(filter, 1) if filter.properties.is_none()
        && filter.other == Some(true)
        && strings(&filter.types) == ["creature"]
        && filter.control.is_none()
        && filter.non_token != Some(true)
        && strings(&filter.non_subtypes).is_empty())
}
