//! Operand lowerers: total functions from one typed AST operand (object,
//! player, filter, amount, target) to its IR operand, or an explicit rejection.
use super::*;

/// CR 201.2a, 205.3m, 105.2c: compare one characteristic against a
/// proved operand. Resolve the original node before lowering the copy.
pub(crate) fn shared_value(
    printed: &ast::ObjectFilter,
    plain: &mut ast::ObjectFilter,
    resolve: impl FnOnce(&ast::ObjectRef) -> Result<SetExpr, Failure>,
) -> Result<Option<Atom>, Failure> {
    let Some(relations) = &printed.characteristic_relations else {
        return Ok(None);
    };
    let fail = || operand("filter", "characteristic_relations");
    let [ast::CharacteristicRelation::SharedValue(shared)] = relations.as_slice() else {
        return Err(fail());
    };
    let ast::CharacteristicOperand::Object(operand) = shared.with.as_ref() else {
        return Err(fail());
    };
    let ast::CharacteristicOperandObjectWhat::ObjectRef(what) = operand.what.as_ref() else {
        return Err(fail());
    };
    if shared.among.is_some() {
        return Err(fail());
    }
    let characteristic = match shared.characteristic {
        ast::SharedCharacteristic::Name => kir::SharedCharacteristic::Name,
        ast::SharedCharacteristic::Color => kir::SharedCharacteristic::Color,
        ast::SharedCharacteristic::CreatureType => kir::SharedCharacteristic::CreatureType,
        _ => return Err(fail()),
    };
    plain.characteristic_relations = None;
    Ok(Some(Atom::SharesValue {
        characteristic,
        set: resolve(what)?,
    }))
}

/// CR 301.5, 303.4: "equipped/enchanted [noun]", the object this Equipment
/// or Aura is attached to, of the printed card type ("permanent" names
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
        pred.0.push(Atom::Type {
            kind: card_kind(&host.noun, "trigger.what.host")?,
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

/// A fixed count within `u32`.
pub(crate) fn fixed_count(amount: &ast::Amount) -> Option<u32> {
    match amount {
        ast::Amount::Fixed(n) => u32::try_from(n.value).ok(),
        _ => None,
    }
}

/// The printed strings of an optional list field.
pub(crate) fn strings(field: &Option<Vec<String>>) -> &[String] {
    field.as_deref().unwrap_or_default()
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
pub(crate) fn cast_object(what: &ast::TriggerCastWhatObjectFilter) -> ast::ObjectFilter {
    macro_rules! twin {
        ($($field:ident),* $(,)?) => {{
            let ast::TriggerCastWhatObjectFilter { $($field),* } = what.clone();
            ast::ObjectFilter { $($field),* }
        }};
    }
    twin!(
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
        attacking_lookup,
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
    )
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

/// A caster or drawer operand: `Some(qualified)` when the player prints
/// only a relation, optionally with a selection id or an `of` operand
/// (`qualified`); `None` for any other field.
pub(crate) fn selector(who: &ast::PlayerRef) -> Option<bool> {
    use ast::PlayerRef as P;
    match who {
        P::You(_)
        | P::YourTeam(_)
        | P::APlayer(_)
        | P::EachPlayer(_)
        | P::EachOpponent(_)
        | P::AnOpponent(_)
        | P::ThatPlayer(_)
        | P::ThosePlayers(_)
        | P::ThePlayer(_)
        | P::TheMonarch(_)
        | P::TheInitiativeHolder(_)
        | P::ActivePlayer(_)
        | P::They(_)
        | P::EnchantedPlayer(_)
        | P::DefendingPlayer(_)
        | P::AttackingPlayer(_) => Some(false),
        P::TargetPlayer(target)
            if target.count.is_none() && target.up_to.is_none() && target.random.is_none() =>
        {
            Some(target.selection_id.is_some())
        }
        P::TargetOpponent(target)
            if target.count.is_none() && target.up_to.is_none() && target.random.is_none() =>
        {
            Some(target.selection_id.is_some())
        }
        P::EachOpponentOf(_) | P::ThatPlayerOrController(_) | P::Controller(_) | P::Owner(_) => {
            Some(true)
        }
        _ => None,
    }
}

pub(crate) fn source_block(block: usize) -> Result<u32, Failure> {
    u32::try_from(block).map_err(|_| invalid("abilities", "structural block limit"))
}

pub(crate) fn bind_target(
    program: &mut SpellProgram,
    slots: &mut BTreeMap<String, u32>,
    id: &str,
    domain: TargetDomain,
) -> Result<u32, Failure> {
    if program.targets.iter().any(|target| {
        target.selection_id != id
            && (domain == TargetDomain::StackOrBattlefield
                || target.domain == TargetDomain::StackOrBattlefield)
    }) {
        return Err(operand("target", "cross_zone:multiple_slots"));
    }
    // CR 115.3, 700.2c: only repeated reads of the same occurrence
    // must agree. Executes checks the complete selected program's routes.
    if id.is_empty() {
        return Err(unsupported("targets", "empty target selection"));
    }
    if let Some(slot) = slots.get(id) {
        if program.targets[*slot as usize].domain != domain {
            return Err(unsupported(
                "targets",
                "conflicting target occurrence domain",
            ));
        }
        return Ok(*slot);
    }
    let slot = u32::try_from(program.targets.len())
        .map_err(|_| invalid("targets", "structural slot limit"))?;
    program.targets.push(TargetSpec::new(slot, id, domain));
    slots.insert(id.into(), slot);
    Ok(slot)
}

/// What an ability's resolving instructions may refer back to besides their
/// own steps: the trigger's event roles (CR 603.2, 608.2h) and whether the
/// event object is the source itself (CR 201.5, 700.7).
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Scope {
    pub(crate) event: EventRoles,
    pub(crate) event_is_source: bool,
    /// CR 603.7d: a delayed trigger created by a spell has that spell as its source.
    pub(crate) spell_source: bool,
    pub(crate) floor: Floor,
    /// CR 603.7c: the enclosing instruction whose result this ability captured.
    pub(crate) captured_result: Option<u32>,
    /// CR 603.7c: the enclosing event role captured by this delayed ability.
    pub(crate) captured_event_object: Option<kir::EventObjectRole>,
    /// CR 603.7c: the account's slot of the creator's target this delayed
    /// ability captured (`Node::Delayed::capture_target`).
    pub(crate) captured_target: Option<i64>,
    /// CR 113.6m: the ability functions from its card's graveyard or hand.
    pub(crate) own_zone_source: bool,
    /// CR 107.3a, 602.2b: the activation's X is the number of counters its
    /// "Remove X counters" cost removed.
    pub(crate) counter_x: bool,
}

/// CR 603.2: the roles a trigger's lowered event pattern supplies to its
/// resolving instructions, in the kernel's vocabulary. They name what the
/// event carries, never what a pronoun names: the block account decides
/// that "that player" is the event's player, or the controller of its
/// object, and a lowerer reads the role here only to spell the account's
/// answer in KIR.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct EventRoles {
    players: u16,
    objects: u16,
    battlefield_objects: u16,
    source_objects: u16,
    amount: Option<kir::EventAmountRole>,
}

impl EventRoles {
    pub(crate) fn of(pattern: &kir::EventPattern) -> Self {
        let players = kir::EventPlayerRole::ALL
            .into_iter()
            .filter(|&role| pattern.supplies_player(role))
            .fold(0, |bits, role| bits | (1 << role as u16));
        let mut objects = 0;
        let mut battlefield_objects = 0;
        let mut source_objects = 0;
        for role in kir::EventObjectRole::ALL {
            let bit = 1 << role as u16;
            if pattern.supplies_battlefield_object(role) {
                battlefield_objects |= bit;
            }
            if pattern.supplies_object(role) {
                objects |= bit;
                if pattern
                    .alternatives()
                    .all(|leaf| leaf.object_role_predicate(role) == Some(&Pred::source()))
                {
                    source_objects |= bit;
                }
            }
        }
        Self {
            players,
            objects,
            battlefield_objects,
            source_objects,
            amount: pattern
                .supplies_amount(kir::EventAmountRole::Occurrence)
                .then_some(kir::EventAmountRole::Occurrence),
        }
    }

    pub(crate) fn supplies_amount(self, role: kir::EventAmountRole) -> bool {
        self.amount == Some(role)
    }

    pub(crate) fn supplies_object(self, role: kir::EventObjectRole) -> bool {
        self.objects & (1 << role as u16) != 0
    }

    pub(crate) fn supplies_battlefield_object(self, role: kir::EventObjectRole) -> bool {
        self.battlefield_objects & (1 << role as u16) != 0
    }

    pub(crate) fn source_object(self, role: kir::EventObjectRole) -> bool {
        self.source_objects & (1 << role as u16) != 0
    }

    pub(crate) fn has_source_object(self) -> bool {
        self.source_objects != 0
    }

    pub(crate) fn supplies(self, role: kir::EventPlayerRole) -> bool {
        self.players & (1 << role as u16) != 0
    }
}

/// CR 700.2, 700.2c: where one chosen mode's own targets and instructions
/// begin in a program that several chosen modes share. A pronoun in the
/// mode refers only to that mode's text, never an earlier mode's.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Floor {
    pub(crate) targets: usize,
    pub(crate) instructions: usize,
}

// ---------------------------------------------------------------------------
// Typed operands. Each lowerer reads one operand kind as its complete
// generated AST type (`crate::ast`) and either returns its IR operand or
// rejects under `operand:<kind>:<shape>`: the AST field or variant it does
// not represent. No printed field is skipped and no JSON literal is compared.
// Pinned CR 115, 601.2c, 608.2b-h, 202.3a.
// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
// ---------------------------------------------------------------------------

/// Decode a JSON fixture as its generated AST operand type. Reject explicit
/// nulls before decoding, as the compiler does at the whole-ability boundary.
#[cfg(test)]
pub(crate) fn typed<T: serde::de::DeserializeOwned>(
    value: &impl serde::Serialize,
    kind: &str,
) -> Result<T, Failure> {
    let value = serde_json::to_value(value)
        .map_err(|e| invalid("operand", format!("operand:{kind}: {e}")))?;
    if let Some(field) = null_field(&value, kind) {
        return Err(operand(kind, format!("null:{field}")));
    }
    serde_json::from_value(value).map_err(|e| invalid("operand", format!("operand:{kind}: {e}")))
}

/// The field of the first `null` at any depth: an object member whose value
/// is `null`, or a `null` element of an array, named by the array's field
/// (`enclosing` for a top-level array, or for a root that is itself `null`).
pub(crate) fn null_field(value: &serde_json::Value, enclosing: &str) -> Option<String> {
    match value {
        serde_json::Value::Null => Some(enclosing.to_owned()),
        serde_json::Value::Object(members) => members.iter().find_map(|(key, member)| {
            if member.is_null() {
                Some(key.clone())
            } else {
                null_field(member, key)
            }
        }),
        serde_json::Value::Array(items) => items.iter().find_map(|item| {
            if item.is_null() {
                Some(enclosing.to_owned())
            } else {
                null_field(item, enclosing)
            }
        }),
        _ => None,
    }
}

/// The named rejection of one operand shape.
pub(crate) fn operand(kind: &str, shape: impl AsRef<str>) -> Failure {
    unsupported("operand", format!("operand:{kind}:{}", shape.as_ref()))
}

/// The snake-case name of a generated enum variant, for a rejection code.
pub(crate) fn variant<T: std::fmt::Debug>(value: &T) -> String {
    let debug = format!("{value:?}");
    let name: String = debug.chars().take_while(|c| c.is_alphanumeric()).collect();
    let mut out = String::new();
    for (i, c) in name.chars().enumerate() {
        if c.is_uppercase() && i > 0 {
            out.push('_');
        }
        out.push(c.to_ascii_lowercase());
    }
    out
}

/// CR 608.2h: an "all"/"each" operand is the set of battlefield permanents
/// that satisfy its whole filter when the instruction is performed.
///
/// CR 109.1, 201.5: a printed "other" in a permanent's own ability
/// excludes that ability's exact source. Composition proves the referent
/// for every such operand before lowering
/// ([`Resolution::source_exclusions`](crate::resolution::Resolution::source_exclusions)); a spell's "other"
/// names an antecedent instead and rejects here. A printed X is the
/// announced X only when `announced` holds (no sentence binds X).
pub(crate) fn lower_board_set(
    what: &ast::ObjectRef,
    context: Context,
    announced: bool,
) -> Result<SetExpr, Failure> {
    if let Some(rest) = picked_rest(what) {
        return Ok(rest);
    }
    let filter = match what {
        ast::ObjectRef::All(set) => &set.filter,
        ast::ObjectRef::Each(set) => &set.filter,
        other => return Err(operand("set", format!("ref_{}", variant(other)))),
    };
    Ok(SetExpr::battlefield(board_filter(
        filter, context, announced,
    )?))
}

/// The predicate of a battlefield operand read at resolution, ending with
/// the source exclusion its printed "other" denotes in a permanent's own
/// ability (CR 608.2c reads "other"; CR 109.1, 201.5 name the source). Composition proves that referent for every
/// such operand before lowering; a spell's "other" rejects here.
pub(crate) fn board_filter(
    filter: &ast::ObjectFilter,
    context: Context,
    announced_bound: bool,
) -> Result<Pred, Failure> {
    let mut plain = filter.clone();
    let other = match plain.other.take() {
        None => false,
        Some(true) if context != Context::Spell => true,
        Some(true) => return Err(operand("filter", "other")),
        Some(false) => return Err(operand("filter", "other:false")),
    };
    // The history clause is lowered first, so its own refusals name it.
    let mut history = Vec::new();
    if let Some(clause) = plain.combat_history.take() {
        history.push(combat_history(&clause, "filter")?);
    }
    if let Some(clause) = plain.zone_change_history.take() {
        history.push(zone_change_history(&clause, None, "filter")?);
    }
    let site = FilterSite {
        announced: announced_bound,
        ..FilterSite::new(PlayerExpr::you(context))
    };
    let mut pred = lower_filter_for(&plain, &site)?;
    pred.0.extend(history);
    if other {
        pred.0.push(Atom::IsNot {
            object: Ref::Source,
        });
    }
    Ok(pred)
}

/// CR 205.2a: a printed card type, by its AST spelling.
pub(crate) fn card_kind(kind: &str, name: &str) -> Result<CardKind, Failure> {
    spelled(kind).ok_or_else(|| operand(name, format!("type:{kind}")))
}

/// CR 702.147a: a grant of the marker alone would omit its attack trigger.
pub(crate) fn check_keyword_grant(name: &str) -> Result<(), Failure> {
    if name == "decayed" {
        return Err(operand("granted_keyword", name));
    }
    Ok(())
}

/// The unit variant whose serde spelling is `name`.
pub(crate) fn spelled<T: serde::de::DeserializeOwned>(name: &str) -> Option<T> {
    T::deserialize(serde::de::value::StrDeserializer::<serde::de::value::Error>::new(name)).ok()
}

/// CR 105.1: the five colors.
pub(crate) fn color(color: &ast::Color) -> Color {
    match color {
        ast::Color::White => Color::W,
        ast::Color::Blue => Color::U,
        ast::Color::Black => Color::B,
        ast::Color::Red => Color::R,
        ast::Color::Green => Color::G,
    }
}

/// A printed list term: present lists are never empty.
pub(crate) fn listed<'a, T>(list: &'a Option<Vec<T>>, field: &str) -> Result<&'a [T], Failure> {
    match list {
        None => Ok(&[]),
        Some(items) if items.is_empty() => Err(operand("filter", format!("{field}:empty"))),
        Some(items) => Ok(items),
    }
}

/// "artifact or enchantment": one `allOf` group of single-type alternatives.
pub(crate) fn type_alternatives(
    all_of: &[ast::ObjectFilter],
    kind: &str,
) -> Result<Vec<CardKind>, Failure> {
    let [group] = all_of else {
        return Err(operand(kind, "all_of:conjunction"));
    };
    let alternatives = match (only_field(group), group.any_of.as_deref()) {
        (Some("any_of"), Some(alternatives)) => alternatives,
        _ => return Err(operand(kind, "all_of:group")),
    };
    if alternatives.len() < 2 {
        return Err(operand(kind, "any_of:alternatives"));
    }
    alternatives
        .iter()
        .map(
            |alternative| match (only_field(alternative), alternative.types.as_deref()) {
                (Some("types"), Some([only])) => card_kind(only, kind),
                _ => Err(operand(kind, "any_of:alternative")),
            },
        )
        .collect()
}

/// CR 608.2h: every printed term of a board filter becomes one predicate
/// atom, in this fixed order; a term with no atom rejects the operand.
pub(crate) fn lower_filter(filter: &ast::ObjectFilter, context: Context) -> Result<Pred, Failure> {
    lower_filter_for(filter, &FilterSite::new(PlayerExpr::you(context)))
}

/// CR 608.2h: a board filter one bound object is tested against, as it is
/// now or as it last existed; "you" is the reading site's controller.
pub(crate) fn lower_object_filter(
    filter: &ast::ObjectFilter,
    you: PlayerExpr,
) -> Result<Pred, Failure> {
    lower_filter_for(filter, &FilterSite::new(you))
}

/// What a resolution choice binds for the steps lowered after it.
#[derive(Clone)]
pub(crate) enum Chosen {
    /// CR 608.2c-d: a chosen type, read by "the chosen type".
    Type,
    /// CR 105.4, 608.2d: one chosen colour, read by "the chosen color".
    Color,
    /// CR 706.2: a rolled die's result, read by "the result".
    Die,
    /// CR 701.38a-b: a finished vote between these words, read by "for each
    /// <word> vote" and "if <word> gets more votes".
    Vote(Vec<String>),
    /// CR 608.2c-d: objects picked at random from the battlefield objects
    /// `pool` matches, read by "the rest" (the pool without them).
    Pool(Pred),
}

thread_local! {
    /// CR 608.2c-d: the variable a resolution choice binds while the steps
    /// after it lower, what it binds, and whether one of them read it.
    static CHOSEN: std::cell::RefCell<Option<(u32, Chosen, bool)>> = const { std::cell::RefCell::new(None) };
}

/// Restores the enclosing chosen value when the choice's steps end.
pub(crate) struct ChosenValueScope {
    previous: Option<(u32, Chosen, bool)>,
}

impl ChosenValueScope {
    /// One of the choice's steps read the chosen value.
    pub(crate) fn read(&self) -> bool {
        CHOSEN.with_borrow(|chosen| chosen.as_ref().is_some_and(|(_, _, read)| *read))
    }
}

impl Drop for ChosenValueScope {
    fn drop(&mut self) {
        CHOSEN.set(self.previous.take());
    }
}

/// Offer `var`, what a resolution choice binds, to the steps lowered while
/// the returned scope lives.
pub(crate) fn bind_chosen(var: u32, chosen: Chosen) -> ChosenValueScope {
    ChosenValueScope {
        previous: CHOSEN.replace(Some((var, chosen, false))),
    }
}

/// The variable of the enclosing choice when it binds what `wanted`
/// accepts, marked read.
fn read_chosen(wanted: impl Fn(&Chosen) -> bool) -> Option<(u32, Chosen)> {
    CHOSEN.with_borrow_mut(|chosen| {
        let (var, kind, read) = chosen.as_mut().filter(|(_, kind, _)| wanted(kind))?;
        *read = true;
        Some((*var, kind.clone()))
    })
}

/// CR 608.2c-d: "the chosen type" names the value an enclosing resolution
/// choice binds; reading it marks it read.
pub(crate) fn read_chosen_value(chosen: &ast::ObjectFilterChosenType) -> Result<Atom, Failure> {
    chosen_type_atom(chosen.kind.is_some(), false, false)
}

/// CR 205.3, 607.2d, 608.2c-d: "of the chosen type" (or, `negated`, "that
/// isn't of the chosen type"). A resolution choice in scope binds it;
/// otherwise, at a site that reads its source's linked choice, it is that
/// choice, which a continuous effect reads while it applies.
fn chosen_type_atom(kind: bool, negated: bool, source_choice: bool) -> Result<Atom, Failure> {
    let field = if negated {
        "not_chosen_type"
    } else {
        "chosen_type"
    };
    if kind {
        return Err(operand("filter", format!("{field}:kind")));
    }
    if source_choice {
        // A resolution's choice is gone once that resolution ends.
        if chosen_value_bound() {
            return Err(operand("filter", "chosen_type:resolution"));
        }
        if negated {
            return Err(operand("filter", field));
        }
        return Ok(Atom::SourceChosenCreatureType {});
    }
    let (var, _) =
        read_chosen(|kind| matches!(kind, Chosen::Type)).ok_or_else(|| operand("filter", field))?;
    Ok(Atom::ChosenValue { var, negated })
}

/// A resolution choice's type or colour is in scope, so "the chosen" one
/// is never its source's entry choice.
pub(crate) fn chosen_value_bound() -> bool {
    CHOSEN.with_borrow(|chosen| matches!(chosen, Some((_, Chosen::Type | Chosen::Color, _))))
}

/// CR 608.2d: the variable of the enclosing colour choice, marked read.
pub(crate) fn read_chosen_color() -> Option<u32> {
    read_chosen(|kind| matches!(kind, Chosen::Color)).map(|(var, _)| var)
}

/// CR 706.2: "the result" of the die an enclosing roll binds.
pub(crate) fn read_die_result(result: &ast::AmountDiceResult) -> Result<Amount, Failure> {
    if result.measure != ast::AmountDiceResultMeasure::Result {
        return Err(operand(
            "amount",
            format!("dice-result:{}", result.measure.as_str()),
        ));
    }
    let (var, _) = read_chosen(|kind| matches!(kind, Chosen::Die))
        .ok_or_else(|| operand("amount", "dice-result:unbound"))?;
    Ok(Amount::Var {
        of: Ref::BoundVar { id: var },
    })
}

/// CR 701.38a-b: the votes for `word` in the enclosing vote, marked read.
pub(crate) fn read_vote_count(word: &str) -> Result<Amount, Failure> {
    let Some((var, Chosen::Vote(words))) = read_chosen(|kind| matches!(kind, Chosen::Vote(_)))
    else {
        return Err(operand("amount", "vote-count:unbound"));
    };
    let word = words
        .iter()
        .position(|named| named == word)
        .ok_or_else(|| unsupported("effects.steps", "verb:vote:unknown_word"))?;
    Ok(Amount::Votes {
        var,
        word: u32::try_from(word).map_err(|_| operand("amount", "vote-count:word"))?,
    })
}

/// CR 608.2c: "all other [pool]" after a kept set ("sacrifices all other
/// nonland permanents they control", "sacrifices the rest" of a per-type
/// choice): `pool` without the kept objects. None when no pick is in scope.
pub(crate) fn kept_rest(mut pool: Pred) -> Option<SetExpr> {
    let (var, _) = read_chosen(|kind| matches!(kind, Chosen::Pool(_)))?;
    pool.0.push(Atom::IsNot {
        object: Ref::BoundVar { id: var },
    });
    Some(SetExpr::battlefield(pool))
}

/// CR 608.2c: "the rest" after a random pick or a kept set: the battlefield
/// objects its pool matches, without the picked ones. None when no pick is
/// in scope or `what` names another rest.
pub(crate) fn picked_rest(what: &ast::ObjectRef) -> Option<SetExpr> {
    let ast::ObjectRef::Rest(rest) = what else {
        return None;
    };
    if !matches!(
        rest.as_ref(),
        ast::ObjectRefRest {
            of: None,
            exclude: None
        }
    ) {
        return None;
    }
    let (var, Chosen::Pool(mut pool)) = read_chosen(|kind| matches!(kind, Chosen::Pool(_)))? else {
        return None;
    };
    pool.0.push(Atom::IsNot {
        object: Ref::BoundVar { id: var },
    });
    Some(SetExpr::battlefield(pool))
}

/// Where a filter is read: what its site lets its terms name.
#[derive(Clone)]
pub(crate) struct FilterSite {
    /// CR 109.5: the player "you" names at this site.
    you: PlayerExpr,
    /// CR 107.3: the value of X announced for this invocation is bound.
    announced: bool,
    /// CR 607.2d: "the chosen type" is the source's linked choice.
    source_choice: bool,
}

impl FilterSite {
    pub(crate) fn new(you: PlayerExpr) -> Self {
        Self {
            you,
            announced: false,
            source_choice: false,
        }
    }

    /// A permanent's own continuous effect or spend rule, which reads its
    /// source's linked choice.
    pub(crate) fn linked(you: PlayerExpr) -> Self {
        Self {
            source_choice: true,
            ..Self::new(you)
        }
    }
}

/// The one lowering of a filter's terms to predicate atoms; a term with no
/// atom at `site` rejects the operand.
pub(crate) fn lower_filter_for(
    filter: &ast::ObjectFilter,
    site: &FilterSite,
) -> Result<Pred, Failure> {
    let (you, announced_bound, source_choice) = (&site.you, site.announced, site.source_choice);
    if let Some(field) = present_fields(filter)
        .into_iter()
        .find(|field| !BOARD_FILTER_TERMS.contains(field))
    {
        return Err(operand("filter", field));
    }
    let mut atoms = vec![];
    if let Some(chosen) = &filter.chosen_type {
        atoms.push(chosen_type_atom(
            chosen.kind.is_some(),
            false,
            source_choice,
        )?);
    }
    if let Some(chosen) = &filter.not_chosen_type {
        atoms.push(chosen_type_atom(
            chosen.kind.is_some(),
            true,
            source_choice,
        )?);
    }
    // CR 110.1: "permanent" names the zone, which the set already fixes.
    match &filter.cls {
        None | Some(ast::ObjectFilterCls::Permanent) => {}
        Some(ast::ObjectFilterCls::Token) => atoms.push(Atom::Token),
        Some(other) => return Err(operand("filter", format!("cls:{}", variant(other)))),
    }
    // CR 205.2: a list of card types requires every one of them.
    for kind in listed(&filter.types, "types")? {
        atoms.push(Atom::Type {
            kind: card_kind(kind, "filter")?,
        });
    }
    if let Some(all_of) = &filter.all_of {
        match type_alternatives(all_of, "filter") {
            Ok(kinds) => atoms.push(Atom::AnyType { kinds }),
            Err(error) => atoms.push(
                color_alternatives(all_of)
                    .or_else(|| type_or_subtype_alternatives(all_of))
                    .ok_or(error)?,
            ),
        }
    }
    for kind in listed(&filter.non_types, "non_types")? {
        atoms.push(Atom::NotType {
            kind: card_kind(kind, "filter")?,
        });
    }
    for (list, field, legendary, basic) in [
        (
            &filter.supertypes,
            "supertypes",
            Atom::Legendary,
            Atom::Basic,
        ),
        (
            &filter.non_supertypes,
            "non_supertypes",
            Atom::NotLegendary,
            Atom::NotBasic,
        ),
    ] {
        for supertype in listed(list, field)? {
            atoms.push(match supertype.as_str() {
                "legendary" => legendary.clone(),
                "basic" => basic.clone(),
                other => return Err(operand("filter", format!("{field}:{other}"))),
            });
        }
    }
    for subtype in listed(&filter.subtypes, "subtypes")? {
        if subtype.is_empty() {
            return Err(operand("filter", "subtypes:empty"));
        }
        atoms.push(Atom::Subtype {
            subtype: subtype.clone(),
        });
    }
    for subtype in listed(&filter.non_subtypes, "non_subtypes")? {
        if subtype.is_empty() {
            return Err(operand("filter", "non_subtypes:empty"));
        }
        atoms.push(Atom::NotSubtype {
            subtype: subtype.clone(),
        });
    }
    atoms.extend(name_atoms(filter, "filter")?);
    for c in listed(&filter.colors, "colors")? {
        atoms.push(Atom::Color { color: color(c) });
    }
    for c in listed(&filter.non_colors, "non_colors")? {
        atoms.push(Atom::NotColor { color: color(c) });
    }
    lower_color_cardinality(filter, &mut atoms)?;
    if let Some(player) = filter.controlled_by.as_deref() {
        if !matches!(player, ast::PlayerRef::EnchantedPlayer(_)) {
            return Err(operand("filter", "controlled_by"));
        }
        atoms.push(Atom::ControlledBy {
            player: PlayerExpr::Is {
                who: kir::Ref::AttachedPlayer,
            },
        });
    }
    if let Some(control) = &filter.control {
        atoms.push(lower_control(control, you)?);
    }
    if filter.ring_bearer.is_some() {
        atoms.push(Atom::Designated {
            designation: kir::ObjectDesignation::RingBearer,
        });
    }
    for status in listed(&filter.status, "status")? {
        atoms.push(match status.as_str() {
            "tapped" => Atom::Tapped,
            "untapped" => Atom::Untapped,
            "attacking" => Atom::Attacking { defender: None },
            "unblocked" => Atom::Unblocked,
            "modified" => Atom::Modified,
            "equipped" => Atom::Equipped,
            "goaded" => Atom::Designated {
                designation: kir::ObjectDesignation::Goaded,
            },
            "monstrous" => Atom::Designated {
                designation: kir::ObjectDesignation::Monstrous,
            },
            other => return Err(operand("filter", format!("status:{other}"))),
        });
    }
    if let Some(defenders) = &filter.attacking {
        atoms.push(attacked_player(defenders, you)?);
    }
    match filter.non_token {
        None => {}
        Some(true) => atoms.push(Atom::NotToken),
        Some(false) => return Err(operand("filter", "non_token:false")),
    }
    for (list, field, has) in [
        (&filter.with_ability, "with_ability", true),
        (&filter.without_ability, "without_ability", false),
    ] {
        for ability in listed(list, field)? {
            let name = match ability.as_str() {
                "first-strike" => "first strike",
                "double-strike" => "double strike",
                other => other,
            };
            let keyword = spelled::<KeywordAbility>(name)
                .ok_or_else(|| operand("filter", format!("{field}:{ability}")))?;
            atoms.push(if has {
                Atom::Keyword { keyword }
            } else {
                Atom::NotKeyword { keyword }
            });
        }
    }
    for property in listed(&filter.properties, "properties")? {
        atoms.push(filter_property(property, announced_bound)?);
    }
    // CR 108.3, 110.2: ownership is independent of current control.
    match filter.own {
        Some(ast::ObjectFilterOwn::You) => atoms.push(Atom::OwnedBy {
            player: you.clone(),
        }),
        Some(owner) => return Err(operand("filter", format!("own:{}", owner.as_str()))),
        None => {}
    }
    lower_counter_constraints(filter, "filter", &mut atoms)?;
    // CR 903.3d: designation and control are independent, so the printed
    // controller qualifier stays its own atom above.
    if filter.commander.is_some() {
        atoms.push(Atom::CommanderOf {
            player: PlayerExpr::EachPlayer,
        });
    }
    Ok(Pred(atoms))
}

/// "a [filter]": exactly one object, with no quantity qualifier.
pub(crate) fn one_filter(what: &ast::ObjectRef) -> Option<&ast::ObjectFilter> {
    let ast::ObjectRef::Filter(what) = what else {
        return None;
    };
    match what.as_ref() {
        ast::ObjectRefFilter {
            filter,
            count,
            up_to: None,
            group_constraints: None,
            random: None,
        } if matches!(count.as_ref(), ast::Amount::Fixed(n) if n.value == 1) => Some(filter),
        _ => None,
    }
}

/// CR 508.1b: a single planeswalker with only a controller qualifier.
pub(crate) fn attacked_planeswalker(
    what: &ast::ObjectRef,
    you: &PlayerExpr,
    error: impl Fn(&str) -> Failure,
) -> Result<PlayerExpr, Failure> {
    let reject = || error("");
    let filter = one_filter(what).ok_or_else(reject)?;
    let types = filter.types.as_deref().ok_or_else(reject)?;
    if types.iter().any(|kind| kind == "battle") {
        return Err(error(":battle"));
    }
    if types != ["planeswalker"]
        || !matches!(
            present_fields(filter).as_slice(),
            ["types"] | ["types", "control"]
        )
    {
        return Err(reject());
    }
    match filter.control {
        None => Ok(PlayerExpr::EachPlayer),
        Some(ast::ObjectFilterControl::You) => Ok(you.clone()),
        Some(ast::ObjectFilterControl::Opponent | ast::ObjectFilterControl::NotYou) => {
            Ok(PlayerExpr::opponents_of(you.clone()))
        }
        _ => Err(reject()),
    }
}

/// CR 506.2, 508.1b: board and target filters read the same alternatives
/// relative to the controller of the spell or ability.
fn attacked_player(defenders: &[ast::CombatDefender], you: &PlayerExpr) -> Result<Atom, Failure> {
    use ast::CombatDefender::{Object, Player};
    let reject = |detail: &str| operand("filter", format!("attacking:{detail}"));
    let (defender, planeswalker_controller) = match defenders {
        [Player(player)] => (player, None),
        [Player(player), Object(object)] | [Object(object), Player(player)] => {
            let controller = attacked_planeswalker(&object.what, you, |suffix| {
                reject(&format!("object{suffix}"))
            })?;
            (player, Some(controller))
        }
        _ => return Err(reject("defenders")),
    };
    let who = match &*defender.who {
        ast::PlayerRef::You(_) => you.clone(),
        ast::PlayerRef::AnOpponent(_) => PlayerExpr::opponents_of(you.clone()),
        ast::PlayerRef::APlayer(_) => PlayerExpr::EachPlayer,
        _ => return Err(reject("player")),
    };
    let test = kir::AttackDefenderTest {
        player: Some(kir::AttackPlayerTest::Player { who }),
        planeswalker_controller,
    };
    if !test.filter_readable() {
        return Err(reject("binding"));
    }
    Ok(Atom::Attacking {
        defender: Some(test),
    })
}

/// CR 201.2, 201.6: "named <name>" and "not named <name>" compare the
/// printed Oracle name with each of an object's names; an object with no
/// name (CR 708.2a) is not named anything. Printings with an alternate
/// printed or flavour name are the same Oracle card (CR 201.3), so the
/// Oracle name is the whole comparison. This is the only lowering of
/// both atoms, shared by board and target filters.
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
fn name_atoms(filter: &ast::ObjectFilter, kind: &str) -> Result<Vec<Atom>, Failure> {
    let mut atoms = vec![];
    if let Some(printed) = &filter.name {
        let ast::ObjectFilterName { name: _, value } = &**printed;
        if value.is_empty() {
            return Err(operand(kind, "name:empty"));
        }
        atoms.push(Atom::Named {
            name: value.clone(),
        });
    }
    if let Some(printed) = &filter.not_name {
        let ast::ObjectFilterNotName { name: _, value } = &**printed;
        if value.is_empty() {
            return Err(operand(kind, "not_name:empty"));
        }
        atoms.push(Atom::NotNamed {
            name: value.clone(),
        });
    }
    Ok(atoms)
}

/// CR 105.1–2: tests of the five current colors (CR 613.1e), represented
/// by the same conjunctive and disjunctive predicates as named colors.
fn lower_color_cardinality(
    filter: &ast::ObjectFilter,
    atoms: &mut Vec<Atom>,
) -> Result<(), Failure> {
    match filter.colorless {
        None => {}
        Some(true) => atoms.extend(COLORS.map(|color| Atom::NotColor { color })),
        Some(false) => atoms.push(Atom::AnyOf {
            alternatives: COLORS.map(|color| Pred(vec![Atom::Color { color }])).into(),
        }),
    }
    match filter.monocolored {
        None => {}
        Some(true) => atoms.push(Atom::monocolored()),
        Some(false) => return Err(operand("filter", "monocolored:false")),
    }
    match filter.multicolored {
        None => {}
        Some(true) => atoms.push(Atom::multicolored()),
        Some(false) => return Err(operand("filter", "multicolored:false")),
    }
    Ok(())
}

const COLORS: [Color; 5] = [Color::W, Color::U, Color::B, Color::R, Color::G];

/// One conjunct containing only a disjunction of at least two alternatives.
fn single_group(all_of: &[ast::ObjectFilter]) -> Option<&[ast::ObjectFilter]> {
    let [group] = all_of else { return None };
    match (only_field(group), group.any_of.as_deref()) {
        (Some("any_of"), Some(terms @ [_, _, ..])) => Some(terms),
        _ => None,
    }
}

/// CR 205.2b, 205.3: each alternative tests one card type or subtype.
/// The group's surrounding qualifiers still apply to every alternative.
fn type_or_subtype_alternatives(all_of: &[ast::ObjectFilter]) -> Option<Atom> {
    let alternatives = single_group(all_of)?
        .iter()
        .map(|term| {
            let atom = match only_field(term)? {
                "types" => {
                    let [name] = term.types.as_deref()? else {
                        return None;
                    };
                    Atom::Type {
                        kind: card_kind(name, "filter").ok()?,
                    }
                }
                "subtypes" => {
                    let [name] = term.subtypes.as_deref()? else {
                        return None;
                    };
                    if name.is_empty() {
                        return None;
                    }
                    Atom::Subtype {
                        subtype: name.clone(),
                    }
                }
                _ => return None,
            };
            Some(Pred(vec![atom]))
        })
        .collect::<Option<_>>()?;
    Some(Atom::AnyOf { alternatives })
}

fn color_alternatives(all_of: &[ast::ObjectFilter]) -> Option<Atom> {
    let alternatives = single_group(all_of)?
        .iter()
        .map(
            |alternative| match (only_field(alternative), alternative.colors.as_deref()) {
                (Some("colors"), Some([printed])) => Some(Pred(vec![Atom::Color {
                    color: color(printed),
                }])),
                _ => None,
            },
        )
        .collect::<Option<_>>()?;
    Some(Atom::AnyOf { alternatives })
}

/// CR 107.3a, 608.2h: only a site with an announced X can read it
/// as a comparison bound. Strict inequalities keep their signed offset.
fn filter_property(property: &ast::PropertyConstraint, announced: bool) -> Result<Atom, Failure> {
    if announced && matches!(&*property.comparison.value, ast::Amount::X(_)) {
        measured_property(property, Amount::announced_x())
    } else {
        lower_fixed_property(property)
    }
}

/// CR 208.1, 202.3: a fixed comparison of power, toughness or mana value.
pub(crate) fn lower_fixed_property(property: &ast::PropertyConstraint) -> Result<Atom, Failure> {
    let (cmp, bound) = fixed_comparison(&property.comparison, "filter", "properties")?;
    property_atom(property, cmp, Amount::fixed(bound))
}

/// CR 208.1, 202.3, 608.2h: power, toughness or mana value compared with
/// a number read as the filter is applied. Integers: "greater than N" is
/// "at least N+1" and "less than N" is "at most N-1" (CR 107.1).
pub(crate) fn measured_property(
    property: &ast::PropertyConstraint,
    value: Amount,
) -> Result<Atom, Failure> {
    let (cmp, value) = match property.comparison.op {
        ast::ComparisonOp::Ge => (Cmp::AtLeast, value),
        ast::ComparisonOp::Gt => (
            Cmp::AtLeast,
            Amount::Sum {
                terms: vec![value, Amount::fixed(1)],
            },
        ),
        ast::ComparisonOp::Le => (Cmp::AtMost, value),
        ast::ComparisonOp::Lt => (
            Cmp::AtMost,
            Amount::Difference {
                minuend: Box::new(value),
                subtrahend: Box::new(Amount::fixed(1)),
            },
        ),
        ast::ComparisonOp::Eq => (Cmp::Exactly, value),
    };
    property_atom(property, cmp, value)
}

fn property_atom(
    property: &ast::PropertyConstraint,
    cmp: Cmp,
    value: Amount,
) -> Result<Atom, Failure> {
    Ok(match property.property {
        ast::PropertyConstraintProperty::Power => Atom::Power { cmp, value },
        ast::PropertyConstraintProperty::Toughness => Atom::Toughness { cmp, value },
        ast::PropertyConstraintProperty::ManaValue => Atom::ManaValue { cmp, value },
        ref other => {
            return Err(operand("filter", format!("properties:{}", variant(other))));
        }
    })
}

/// CR 102.2–3, 608.2h: a count reads the same set as an instruction.
pub(crate) fn lower_player_count(
    count: &ast::AmountPlayerCount,
    context: Context,
    vars: &crate::compose::vars::VarIds,
) -> Result<Amount, Failure> {
    let players = match count.of.as_ref() {
        ast::PlayerRef::Filtered(filtered) => filtered_players(filtered, context, vars, None)?,
        base => player_group(base, context)?,
    };
    Ok(Amount::CountPlayers { players })
}

/// CR 102.3: the base population before testing any member.
fn player_group(base: &ast::PlayerRef, context: Context) -> Result<PlayerExpr, Failure> {
    match base {
        ast::PlayerRef::EachOpponent(_) => Ok(PlayerExpr::opponents(context)),
        ast::PlayerRef::EachPlayer(_) => Ok(PlayerExpr::EachPlayer),
        other => Err(operand("player", format!("base:{}", variant(other)))),
    }
}

/// CR 608.2c/h: bind the same member for the whole predicate. Only a
/// resolving instruction can supply an excluded target or event player.
pub(crate) fn filtered_players(
    filtered: &ast::PlayerRefFiltered,
    context: Context,
    vars: &crate::compose::vars::VarIds,
    excluded: Option<PlayerExpr>,
) -> Result<PlayerExpr, Failure> {
    if filtered.random.is_some() {
        return Err(operand("player", "random"));
    }
    let players = player_group(&filtered.base, context)?;
    let filter = &filtered.filter;
    let member = vars.bind();
    let var = member.id();
    let who = PlayerExpr::Is {
        who: Ref::BoundVar { id: var },
    };
    let condition = if crate::compose::reads_player_history(filter) {
        crate::compose::player_history(
            filter,
            kir::HistoryPlayer::BoundVar { id: var },
            &|detail| operand("player", detail),
        )?
    } else if let Some(excluded) = excluded {
        kir::Cond::Not {
            condition: Box::new(kir::Cond::Among {
                player: who,
                players: excluded,
            }),
        }
    } else {
        player_measure(filter, who, context)?
    };
    Ok(PlayerExpr::Where {
        players: Box::new(players),
        var,
        condition: Box::new(condition),
    })
}

// CR 122.1f, 608.2h: the member's own public counters, permanents or hand size.
fn player_measure(
    filter: &ast::PlayerFilter,
    who: PlayerExpr,
    context: Context,
) -> Result<kir::Cond, Failure> {
    let fields = player_filter_fields(filter);
    let (measure, comparison) = match (&filter.controls, &filter.hand_size) {
        (Some(controls), None) if fields == ["controls"] => {
            let mut filter = lower_filter(&controls.filter, context)?;
            if filter
                .0
                .iter()
                .any(|atom| matches!(atom, Atom::ControlledBy { .. }))
            {
                return Err(operand("player", "controls:controller"));
            }
            filter.0.push(Atom::ControlledBy { player: who });
            (
                Amount::Count {
                    set: SetExpr::battlefield(filter),
                },
                controls.comparison.as_ref(),
            )
        }
        (None, Some(comparison)) if fields == ["handSize"] => (
            Amount::Count {
                set: SetExpr::Matching {
                    zone: kir::ZoneExpr::Hand { of: who },
                    filter: Pred::default(),
                },
            },
            comparison.as_ref(),
        ),
        (None, None) if fields == ["counterConstraints"] => {
            let Some([constraint]) = filter.counter_constraints.as_deref() else {
                return Err(operand("player", "counter_constraints:count"));
            };
            if !matches!(constraint.counter.as_ref(),
                ast::ObjectFilterCounterConstraintsItemCounter::CounterSpec(spec) if spec.r#type == "poison")
            {
                return Err(operand("player", "counter_constraints:kind"));
            }
            (
                Amount::PlayerCounters {
                    player: who,
                    counter: Some(kir::PlayerCounterKind::Poison),
                },
                constraint.comparison.as_ref(),
            )
        }
        _ => {
            return Err(operand("player", format!("filter:{}", fields.join("+"))));
        }
    };
    let value = player_test_value(&comparison.value, context)?;
    let one = || Amount::fixed(1);
    // Integers: "more than N" is "at least N+1" (CR 107.1).
    let (cmp, value) = match comparison.op {
        ast::ComparisonOp::Ge => (Cmp::AtLeast, value),
        ast::ComparisonOp::Gt => (
            Cmp::AtLeast,
            Amount::Sum {
                terms: vec![value, one()],
            },
        ),
        ast::ComparisonOp::Le => (Cmp::AtMost, value),
        ast::ComparisonOp::Lt => (
            Cmp::AtMost,
            Amount::Difference {
                minuend: Box::new(value),
                subtrahend: Box::new(one()),
            },
        ),
        ast::ComparisonOp::Eq => (Cmp::Exactly, value),
    };
    Ok(kir::Cond::Compare {
        left: measure,
        cmp,
        right: value,
    })
}

/// The number a player's measure is compared with: fixed, the controller's
/// own count, or a sum of those.
fn player_test_value(amount: &ast::Amount, context: Context) -> Result<Amount, Failure> {
    match amount {
        ast::Amount::Fixed(number) if number.value >= 0 => Ok(Amount::fixed(number.value)),
        ast::Amount::Count(count) => {
            let counted = lower_count(count, context)?;
            let Amount::Count {
                set: SetExpr::Matching { zone, filter },
            } = &counted
            else {
                return Err(operand("player", "value:count"));
            };
            let yours = match zone {
                kir::ZoneExpr::Hand { of } => of.is_you(),
                kir::ZoneExpr::Battlefield => filter
                    .0
                    .iter()
                    .any(|atom| matches!(atom, Atom::ControlledBy { player } if player.is_you())),
                _ => false,
            };
            if !yours {
                return Err(operand("player", "value:not_yours"));
            }
            Ok(counted)
        }
        ast::Amount::Plus(sum) => Ok(Amount::Sum {
            terms: vec![
                player_test_value(&sum.a, context)?,
                player_test_value(&sum.b, context)?,
            ],
        }),
        other => Err(operand("player", format!("value:{}", variant(other)))),
    }
}

fn fixed_comparison(
    comparison: &ast::Comparison,
    family: &str,
    field: &str,
) -> Result<(Cmp, i64), Failure> {
    let ast::Amount::Fixed(bound) = &*comparison.value else {
        return Err(operand(
            family,
            format!("{field}:{}", variant(&*comparison.value)),
        ));
    };
    let bound = bound.value;
    let overflow = || operand(family, format!("{field}:bound"));
    // Integers: "less than N" is "at most N-1" (CR 107.1).
    Ok(match comparison.op {
        ast::ComparisonOp::Ge => (Cmp::AtLeast, bound),
        ast::ComparisonOp::Gt => (Cmp::AtLeast, bound.checked_add(1).ok_or_else(overflow)?),
        ast::ComparisonOp::Le => (Cmp::AtMost, bound),
        ast::ComparisonOp::Lt => (Cmp::AtMost, bound.checked_sub(1).ok_or_else(overflow)?),
        ast::ComparisonOp::Eq => (Cmp::Exactly, bound),
    })
}

// CR 122.1: count markers on the current permanent. Targets read the
// same facts at announcement and the resolution recheck (CR 601.2c, 608.2b).
// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
fn lower_counter_constraints(
    filter: &ast::ObjectFilter,
    family: &str,
    atoms: &mut Vec<Atom>,
) -> Result<(), Failure> {
    for constraint in listed(&filter.counter_constraints, "counter_constraints")? {
        let (counter, cmp, value) = lower_counter_comparison(constraint, family)?;
        atoms.push(Atom::Counters {
            counter,
            cmp,
            value,
        });
    }
    Ok(())
}

pub(crate) fn lower_counter_comparison(
    constraint: &ast::ObjectFilterCounterConstraintsItem,
    family: &str,
) -> Result<(Option<kir::CounterKind>, Cmp, Quantity), Failure> {
    use ast::ObjectFilterCounterConstraintsItemCounter as Kind;
    let counter = match &*constraint.counter {
        Kind::Any => None,
        Kind::CounterSpec(spec) => Some(
            object_counter_kind(&spec.r#type)
                .map_err(|_| operand(family, "counter_constraints:kind"))?,
        ),
    };
    let (cmp, bound) = fixed_comparison(&constraint.comparison, family, "counter_constraints")?;
    if bound < 0 {
        return Err(operand(family, "counter_constraints:negative"));
    }
    Ok((counter, cmp, bound.into()))
}

/// The controller an object filter names, read for `you`.
fn lower_control(control: &ast::ObjectFilterControl, you: &PlayerExpr) -> Result<Atom, Failure> {
    match control {
        // CR 109.5: "you control" uses the binding for this ability.
        ast::ObjectFilterControl::You => Ok(Atom::ControlledBy {
            player: you.clone(),
        }),
        // CR 102.3: "your opponents control".
        ast::ObjectFilterControl::Opponent | ast::ObjectFilterControl::NotYou => {
            Ok(Atom::ControlledBy {
                player: PlayerExpr::opponents_of(you.clone()),
            })
        }
        other => Err(operand("filter", format!("control:{}", variant(other)))),
    }
}

/// CR 205, 208, 202.3: the printed characteristics a library card is
/// searched for: card types, supertypes, subtypes, colors and fixed
/// comparisons, their conjunctions ("all of") and alternatives ("any of").
/// A card has no controller, status or permanent keywords in a library.
pub(crate) fn lower_card_filter(filter: &ast::ObjectFilter) -> Result<Pred, Failure> {
    lower_printed_filter(filter, PrintedSite::Card { announced: false })
}

/// CR 701.23a: a search can compare a printed characteristic with the
/// X announced for this spell or activation.
pub(crate) fn lower_search_filter(
    filter: &ast::ObjectFilter,
    announced: bool,
) -> Result<Pred, Failure> {
    lower_printed_filter(filter, PrintedSite::Card { announced })
}

/// CR 607.2d: a card filter a triggered ability reads at resolution, where
/// "the chosen type" is its source's linked entry choice. A quoted (granted)
/// ability has no linked choice of its own.
pub(crate) fn lower_linked_card_filter(filter: &ast::ObjectFilter) -> Result<Pred, Failure> {
    lower_printed_filter(filter, PrintedSite::LinkedCard)
}

/// CR 601.2i, 607.2d, 707.10: cast and copy triggers read frozen
/// spell characteristics and the observing source's linked choice.
pub(crate) fn lower_cast_filter(filter: &ast::ObjectFilter) -> Result<Pred, Failure> {
    lower_printed_filter(filter, PrintedSite::Cast)
}

/// CR 115.1, 202.3e, 608.2b: a spell target reads printed characteristics
/// and fixed stack mana value at choice and resolution. CR 109.5: "you
/// control" compares the spell's controller with `you`.
pub(crate) fn lower_stack_spell_filter(
    filter: &ast::ObjectFilter,
    you: &PlayerExpr,
) -> Result<Pred, Failure> {
    let mut spell = filter.clone();
    spell.single_target = None;
    let control = lower_stack_control(spell.control.take(), you)?;
    let mut pred = lower_printed_filter(&spell, PrintedSite::StackTarget)?;
    pred.0.extend(control);
    Ok(pred)
}

/// CR 109.5: "you control" on a stack object, a spell or an ability, reads
/// its controller against `you`; other controllers are not read yet.
pub(crate) fn lower_stack_control(
    control: Option<ast::ObjectFilterControl>,
    you: &PlayerExpr,
) -> Result<Option<Atom>, Failure> {
    match control {
        None => Ok(None),
        Some(ast::ObjectFilterControl::You) => {
            lower_control(&ast::ObjectFilterControl::You, you).map(Some)
        }
        Some(other) => Err(unsupported(
            "effects.steps",
            format!("verb:stack-target:control:{}", variant(&other)),
        )),
    }
}

/// Which characteristics and linked answers the reader can supply.
#[derive(Clone, Copy)]
enum PrintedSite {
    Card { announced: bool },
    LinkedCard,
    Cast,
    StackTarget,
}

fn lower_printed_filter(filter: &ast::ObjectFilter, site: PrintedSite) -> Result<Pred, Failure> {
    let (pred, needs_creature) = printed_terms(filter, site, 0)?;
    if needs_creature {
        return Err(trigger_field("cast", "what"));
    }
    Ok(pred)
}

/// CR 208.3: noncreature spells can have printed stats, but the event
/// matcher reads them only on creatures. Carry a comparison's outstanding
/// constraint up to its enclosing conjunction, including across alternatives.
fn printed_terms(
    filter: &ast::ObjectFilter,
    site: PrintedSite,
    depth: usize,
) -> Result<(Pred, bool), Failure> {
    use ast::PropertyConstraintProperty::{ManaValue, Power, Toughness};
    let source_choice = matches!(site, PrintedSite::LinkedCard | PrintedSite::Cast)
        && !crate::references::in_quoted();
    let spell = matches!(site, PrintedSite::Cast | PrintedSite::StackTarget);
    let mut needs_creature = false;
    if spell {
        let error = || match site {
            PrintedSite::Cast => trigger_field("cast", "what"),
            _ => unsupported(
                "effects.steps",
                "verb:stack-target:object classes or spell characteristics",
            ),
        };
        for property in filter.properties.iter().flatten() {
            match property.property {
                ManaValue => {}
                Power | Toughness if matches!(site, PrintedSite::Cast) => needs_creature = true,
                _ => return Err(error()),
            }
        }
        if depth > 8
            || (depth == 0 && filter.cls != Some(ast::ObjectFilterCls::Spell))
            || filter
                .cls
                .is_some_and(|class| class != ast::ObjectFilterCls::Spell)
            || present_fields(filter).into_iter().any(|field| {
                if field == "chosen_type" {
                    return !source_choice;
                }
                !matches!(
                    field,
                    "cls"
                        | "types"
                        | "non_types"
                        | "subtypes"
                        | "supertypes"
                        | "colors"
                        | "colorless"
                        | "multicolored"
                        | "mana_cost_contains"
                        | "properties"
                        | "all_of"
                        | "any_of"
                )
            })
        {
            return Err(error());
        }
    }
    let mut plain = filter.clone();
    let each = plain.all_of.take();
    let any = plain.any_of.take();
    let permanent = plain.permanent.take().map(|_| Atom::permanent_card());
    // CR 107.3, 202.1: "with {X} in its mana cost"; no other symbol is read.
    let mana_cost_x = match plain.mana_cost_contains.take().as_deref() {
        None => None,
        Some([symbol]) if symbol == "X" => Some(Atom::ManaCostX {}),
        Some(_) => return Err(operand("filter", "mana_cost_contains")),
    };
    match plain.cls.take() {
        None | Some(ast::ObjectFilterCls::Card) => {}
        Some(ast::ObjectFilterCls::Spell) if spell => {}
        Some(other) => return Err(operand("filter", format!("cls:{}", variant(&other)))),
    }
    if let Some(field) = present_fields(&plain).into_iter().find(|field| {
        matches!(
            *field,
            "control" | "status" | "non_token" | "with_ability" | "without_ability"
        )
    }) {
        return Err(operand("filter", format!("library_card:{field}")));
    }
    // Context only names "you" for a control atom, which is rejected above.
    let terms = FilterSite {
        announced: matches!(site, PrintedSite::Card { announced: true }),
        source_choice,
        ..FilterSite::new(PlayerExpr::you(Context::Spell))
    };
    let mut pred = lower_filter_for(&plain, &terms)?;
    pred.0.extend(permanent);
    pred.0.extend(mana_cost_x);
    if spell {
        // Keep the established cast predicate order for existing definitions.
        pred.0
            .sort_by_key(|atom| !matches!(atom, Atom::Subtype { .. }));
    }
    let mut nested = |child: &ast::ObjectFilter| {
        let (pred, needs) = printed_terms(child, site, depth + 1)?;
        needs_creature |= needs;
        Ok::<_, Failure>(pred)
    };
    if let Some(children) = each {
        if children.is_empty() {
            return Err(operand("filter", "all_of:empty"));
        }
        for child in &children {
            pred.0.extend(nested(child)?.0);
        }
    }
    if let Some(children) = any {
        if children.is_empty() {
            return Err(operand("filter", "any_of:empty"));
        }
        let alternatives = children.iter().map(nested).collect::<Result<_, _>>()?;
        pred.0.push(Atom::AnyOf { alternatives });
    }
    let needs_creature = needs_creature && !pred.only_creatures();
    Ok((pred, needs_creature))
}

/// The chosen-cost action supplies the zone and controller (CR 118.1).
/// Preserve conjunctions and alternatives from the printed qualifier.
pub(crate) fn lower_cost_permanent_filter(filter: &ast::ObjectFilter) -> Result<Pred, Failure> {
    let site = FilterSite::new(PlayerExpr::you(Context::Activated));
    if let Ok(pred) = lower_filter_for(filter, &site) {
        return Ok(pred);
    }
    let mut plain = filter.clone();
    let all = plain.all_of.take();
    let any = plain.any_of.take();
    let mut pred = lower_filter_for(&plain, &site)?;
    if let Some(children) = all {
        if children.is_empty() {
            return Err(operand("filter", "all_of:empty"));
        }
        for child in &children {
            pred.0.extend(lower_cost_permanent_filter(child)?.0);
        }
    }
    if let Some(children) = any {
        let alternatives = children
            .iter()
            .map(lower_cost_permanent_filter)
            .collect::<Result<_, _>>()?;
        pred.0.push(Atom::AnyOf { alternatives });
    }
    Ok(pred)
}

/// CR 109.1, 201.5: "other than this" in an ability's own filter is the
/// same exclusion of its source as "other".
fn excludes_this(filter: &ast::ObjectFilter) -> bool {
    matches!(
        filter.other_than.as_deref(),
        Some(ast::ObjectFilterOtherThan::ObjectRef(object))
            if matches!(**object, ast::ObjectRef::This(_))
                || (matches!(**object, ast::ObjectRef::SelfObject(_))
                    && !crate::references::in_quoted())
    )
}

/// CR 109.5, 201.5: bind a live static predicate, including "other".
pub(crate) fn lower_static_filter(filter: &ast::ObjectFilter) -> Result<Pred, Failure> {
    let mut plain = filter.clone();
    let each = plain.all_of.take();
    let any = plain.any_of.take();
    let mut other = plain.other.take();
    let chosen_color = plain.chosen_color.take();
    if other == Some(false) {
        return Err(operand("filter", "other:false"));
    }
    if excludes_this(&plain) {
        plain.other_than = None;
        other = Some(true);
    }
    let mut pred = lower_filter_for(&plain, &FilterSite::linked(PlayerExpr::static_controller()))?;
    if let Some(chosen) = chosen_color {
        if chosen_value_bound() {
            return Err(operand("filter", "chosen-color:resolution"));
        }
        if chosen.which != ast::ObjectFilterChosenColorWhich::Chosen {
            return Err(operand("filter", "chosen-color:which"));
        }
        pred.0.push(Atom::SourceChosenColor {});
    }
    if let Some(children) = each {
        if children.is_empty() {
            return Err(operand("filter", "all_of:empty"));
        }
        for child in &children {
            pred.0.extend(lower_static_filter(child)?.0);
        }
    }
    if let Some(children) = any {
        if children.is_empty() {
            return Err(operand("filter", "any_of:empty"));
        }
        let alternatives = children
            .iter()
            .map(lower_static_filter)
            .collect::<Result<_, _>>()?;
        pred.0.push(Atom::AnyOf { alternatives });
    }
    if other.is_some() {
        pred.0.push(Atom::IsNot {
            object: kir::Ref::Source,
        });
    }
    Ok(pred)
}

/// CR 509.1b, 613.11: a combat restriction's object filter, read from the
/// current object at each declaration, so any keyword may be tested.
pub(crate) fn lower_declaration_filter(filter: &ast::ObjectFilter) -> Result<Pred, Failure> {
    let mut plain = filter.clone();
    let each = plain.all_of.take();
    let any = plain.any_of.take();
    if plain.other.is_some() {
        return Err(operand("filter", "declaration:other"));
    }
    // "Walls and/or creatures with flying": a postmodifier after noun
    // alternatives may name only the last noun, so the parse is ambiguous.
    let nouns = |f: &ast::ObjectFilter| {
        f.any_of.as_ref().is_some_and(|alternatives| {
            alternatives.iter().any(|a| {
                present_fields(a)
                    .iter()
                    .all(|f| matches!(*f, "types" | "subtypes"))
            })
        })
    };
    let postmodified = plain.with_ability.is_some()
        || plain.without_ability.is_some()
        || plain.properties.is_some();
    if postmodified && (each.iter().flatten().any(nouns) || nouns(filter)) {
        return Err(operand("filter", "declaration:postmodified_alternatives"));
    }
    let mut pred = lower_filter_for(&plain, &FilterSite::new(PlayerExpr::static_controller()))?;
    for child in each.iter().flatten() {
        pred.0.extend(lower_declaration_filter(child)?.0);
    }
    if let Some(children) = any {
        if children.is_empty() {
            return Err(operand("filter", "any_of:empty"));
        }
        let alternatives = children
            .iter()
            .map(lower_declaration_filter)
            .collect::<Result<_, _>>()?;
        pred.0.push(Atom::AnyOf { alternatives });
    }
    if each.as_ref().is_some_and(Vec::is_empty) {
        return Err(operand("filter", "all_of:empty"));
    }
    Ok(pred)
}

/// CR 603.2, 109.5, 201.5: the object a trigger event names, relative to
/// the ability's controller; "other" is not the source itself.
pub(crate) fn lower_event_filter(filter: &ast::ObjectFilter) -> Result<Pred, Failure> {
    lower_permanent_filter(filter, &PlayerExpr::you(Context::Triggered))
}

/// CR 607.2d: the object a trigger's own event names, where "the chosen
/// type" is the source's linked entry choice. A quoted (granted) trigger
/// has no linked choice of its own.
pub(crate) fn lower_linked_event_filter(filter: &ast::ObjectFilter) -> Result<Pred, Failure> {
    let you = PlayerExpr::you(Context::Triggered);
    if crate::references::in_quoted() {
        return lower_permanent_filter(filter, &you);
    }
    lower_filter_at(filter, &FilterSite::linked(you))
}

/// A permanent predicate over printed characteristics, alternatives and
/// controller-relative terms. CR 109.5 binds "you" at the reading site.
pub(crate) fn lower_permanent_filter(
    filter: &ast::ObjectFilter,
    you: &PlayerExpr,
) -> Result<Pred, Failure> {
    lower_filter_at(filter, &FilterSite::new(you.clone()))
}

fn lower_filter_at(filter: &ast::ObjectFilter, site: &FilterSite) -> Result<Pred, Failure> {
    let mut plain = filter.clone();
    let each = plain.all_of.take();
    let any = plain.any_of.take();
    let other = plain.other.take();
    if other == Some(false) {
        return Err(operand("filter", "other:false"));
    }
    let mut pred = lower_filter_for(&plain, site)?;
    if let Some(children) = each {
        if children.is_empty() {
            return Err(operand("filter", "all_of:empty"));
        }
        for child in &children {
            pred.0.extend(lower_filter_at(child, site)?.0);
        }
    }
    if let Some(children) = any {
        if children.is_empty() {
            return Err(operand("filter", "any_of:empty"));
        }
        let alternatives = children
            .iter()
            .map(|child| lower_filter_at(child, site))
            .collect::<Result<_, _>>()?;
        pred.0.push(Atom::AnyOf { alternatives });
    }
    if other.is_some() {
        pred.0.push(Atom::IsNot {
            object: kir::Ref::Source,
        });
    }
    Ok(pred)
}

/// The filter terms a board set represents.
const BOARD_FILTER_TERMS: [&str; 29] = [
    "controlled_by",
    "ring_bearer",
    "cls",
    "name",
    "not_name",
    "types",
    "all_of",
    "non_types",
    "supertypes",
    "non_supertypes",
    "subtypes",
    "non_subtypes",
    "colors",
    "non_colors",
    "colorless",
    "monocolored",
    "multicolored",
    "control",
    "status",
    "attacking",
    "non_token",
    "with_ability",
    "without_ability",
    "properties",
    "own",
    "counter_constraints",
    "commander",
    "chosen_type",
    "not_chosen_type",
];

/// The sole printed term of a filter, if it has exactly one.
fn only_field(filter: &ast::ObjectFilter) -> Option<&'static str> {
    match present_fields(filter).as_slice() {
        [field] => Some(field),
        _ => None,
    }
}

/// Every printed term of a filter, by field name. Exhaustive over
/// `ast::ObjectFilter`: a field the parser adds fails to compile here until
/// it is named.
pub(crate) fn present_fields(filter: &ast::ObjectFilter) -> Vec<&'static str> {
    let ast::ObjectFilter {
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
        attacking_lookup,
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
    } = filter;
    let fields: [(&'static str, bool); 79] = [
        (
            "characteristic_relations",
            characteristic_relations.is_some(),
        ),
        ("all_of", all_of.is_some()),
        ("damage_history", damage_history.is_some()),
        ("zone_change_history", zone_change_history.is_some()),
        ("any_of", any_of.is_some()),
        ("none_of", none_of.is_some()),
        ("types", types.is_some()),
        ("non_types", non_types.is_some()),
        ("cls", cls.is_some()),
        ("ability_kind", ability_kind.is_some()),
        ("mana_ability", mana_ability.is_some()),
        ("tap_in_cost", tap_in_cost.is_some()),
        ("loyalty_ability", loyalty_ability.is_some()),
        ("tap_symbol_in_cost", tap_symbol_in_cost.is_some()),
        ("ability_keyword", ability_keyword.is_some()),
        ("ability_source", ability_source.is_some()),
        ("attached_to", attached_to.is_some()),
        ("has_attached", has_attached.is_some()),
        ("blocking", blocking.is_some()),
        ("blocked_by", blocked_by.is_some()),
        ("attacking", attacking.is_some()),
        ("attacking_lookup", attacking_lookup.is_some()),
        ("permanent", permanent.is_some()),
        ("commander", commander.is_some()),
        ("non_commander", non_commander.is_some()),
        ("ring_bearer", ring_bearer.is_some()),
        ("sticker", sticker.is_some()),
        ("subtypes", subtypes.is_some()),
        ("non_subtypes", non_subtypes.is_some()),
        ("supertypes", supertypes.is_some()),
        ("non_supertypes", non_supertypes.is_some()),
        ("colors", colors.is_some()),
        ("non_colors", non_colors.is_some()),
        ("colorless", colorless.is_some()),
        ("multicolored", multicolored.is_some()),
        ("monocolored", monocolored.is_some()),
        ("non_token", non_token.is_some()),
        ("status", status.is_some()),
        ("non_status", non_status.is_some()),
        ("combat_history", combat_history.is_some()),
        ("other", other.is_some()),
        ("other_than", other_than.is_some()),
        ("kicked", kicked.is_some()),
        ("mana_cost_contains", mana_cost_contains.is_some()),
        ("adventure", adventure.is_some()),
        ("control", control.is_some()),
        ("controlled_by", controlled_by.is_some()),
        ("controller_matches", controller_matches.is_some()),
        ("cast", cast.is_some()),
        ("cast_for_keyword_cost", cast_for_keyword_cost.is_some()),
        ("not_cast_this_way", not_cast_this_way.is_some()),
        ("name", name.is_some()),
        ("not_name", not_name.is_some()),
        ("chosen_type", chosen_type.is_some()),
        ("not_chosen_type", not_chosen_type.is_some()),
        ("chosen_color", chosen_color.is_some()),
        ("value_of_choice", value_of_choice.is_some()),
        ("chosen_name", chosen_name.is_some()),
        ("own", own.is_some()),
        ("parity", parity.is_some()),
        ("owned_by", owned_by.is_some()),
        ("zone", zone.is_some()),
        ("outside_game", outside_game.is_some()),
        ("drafted_not_in_deck", drafted_not_in_deck.is_some()),
        ("outside_zone", outside_zone.is_some()),
        ("properties", properties.is_some()),
        ("implicit_comparison", implicit_comparison.is_some()),
        (
            "implicit_same_controller",
            implicit_same_controller.is_some(),
        ),
        ("targets", targets.is_some()),
        ("targets_only", targets_only.is_some()),
        ("single_target", single_target.is_some()),
        ("or_player", or_player.is_some()),
        ("or_opponent", or_opponent.is_some()),
        ("with_ability", with_ability.is_some()),
        ("without_ability", without_ability.is_some()),
        ("has_abilities", has_abilities.is_some()),
        ("counter_constraints", counter_constraints.is_some()),
        ("relation", relation.is_some()),
        ("from_among", from_among.is_some()),
    ];
    fields
        .into_iter()
        .filter_map(|(field, present)| present.then_some(field))
        .collect()
}

/// CR 111.3-111.4: a specified token's recipe, with exactly its printed
/// name, supertypes, types, colours, subtypes, power and toughness and
/// abilities. Every printed field is lowered or rejected by name. A fixed
/// power or toughness is a constant; any other ("X/X ... where X is ...")
/// lowers through `amount`, the step's shared amount lowering (CR 608.2h).
pub(crate) fn lower_token_recipe(
    token: &ast::TokenSpecSpecifiedTokenSpec,
    amount: &mut dyn FnMut(&ast::Amount) -> Result<kir::Amount, Failure>,
) -> Result<TokenRecipe, Failure> {
    let ast::TokenSpecSpecifiedTokenSpec {
        name,
        power,
        toughness,
        colors,
        supertypes,
        types,
        subtypes,
        keywords,
        abilities,
        // The token's entry, not its characteristics (`rules::verbs::tokens`).
        tapped: _,
        attacking: _,
        attacking_defender: _,
        or_planeswalker_they_control: _,
        blocking: _,
    } = token;
    let mut stat = |value: &ast::Amount| match value {
        ast::Amount::Fixed(n) => u32::try_from(n.value)
            .map(|n| kir::Amount::fixed(i64::from(n)))
            .map_err(|_| operand("token_stat", "fixed:range")),
        other => amount(other),
    };
    let (mut legendary, mut snow) = (false, false);
    for supertype in supertypes {
        match supertype.as_str() {
            "legendary" => legendary = true,
            "snow" => snow = true,
            other => return Err(operand("token", format!("supertype:{other}"))),
        }
    }
    let kind_of = |name: &str| match name {
        "creature" => Ok(CardKind::Creature),
        "artifact" => Ok(CardKind::Artifact),
        "enchantment" => Ok(CardKind::Enchantment),
        other => Err(operand("token", format!("type:{other}"))),
    };
    let mut kinds = types
        .iter()
        .map(|t| kind_of(t))
        .collect::<Result<Vec<_>, _>>()?;
    // The creature type leads a multi-type recipe (`TokenRecipe::kind`).
    if let Some(at) = kinds.iter().position(|k| *k == CardKind::Creature) {
        kinds[..=at].rotate_right(1);
    }
    let Some((&kind, additional_types)) = kinds.split_first() else {
        return Err(operand("token", "type:none"));
    };
    let (power, toughness) = match (power, toughness) {
        (Some(power), Some(toughness)) => (Some(stat(power)?), Some(stat(toughness)?)),
        (None, None) => (None, None),
        _ => return Err(operand("token_stat", "missing_power_or_toughness")),
    };
    let colors = colors.iter().map(color).collect();
    // CR 702.73a: a token with changeling is every creature type.
    let changeling = |keyword: &ast::KeywordInstance| {
        keyword.keyword == "changeling" && crate::compose::keywords::bare(keyword)
    };
    let all_creature_types = match keywords.iter().filter(|k| changeling(k)).count() {
        0 => false,
        1 => true,
        _ => {
            return Err(unsupported("effects.token.keywords", "repeated changeling"));
        }
    };
    // CR 702.16a, 702.14c: a token's fixed-colour protection and basic
    // landwalk lower through the printed creature's mappings.
    let keywords = keywords
        .iter()
        .filter(|k| !changeling(k))
        .map(|k| {
            if k.keyword == "landwalk" {
                return crate::compose::keywords::landwalk(kind, k).map(|w| vec![w]);
            }
            if k.keyword == "protection" && crate::compose::keywords::parameters(k) == ["from"] {
                let p = crate::compose::keywords::protection(k.from.as_deref().unwrap_or_default())
                    .map_err(|why| {
                        unsupported("effects.token.keywords", format!("protection:{why}"))
                    })?;
                if !p.qualities.is_empty() || p.dynamic.is_some() {
                    return Err(unsupported("effects.token.keywords", "protection:quality"));
                }
                return Ok(p.keywords);
            }
            if !crate::compose::keywords::bare(k) {
                return Err(unsupported(
                    "effects.token.keywords",
                    "parameterized keyword",
                ));
            }
            KeywordAbility::deserialize(
                serde::de::value::StrDeserializer::<serde::de::value::Error>::new(&k.keyword),
            )
            .map(|k| vec![k])
            .map_err(|_| unsupported("effects.token.keywords", "unsupported keyword"))
        })
        .collect::<Result<Vec<_>, _>>()?
        .concat();
    let mut printed = PrintedAbilities {
        keywords,
        ..PrintedAbilities::default()
    };
    // CR 111.4, 702.147a: the token has this trigger intrinsically.
    if printed.keywords.contains(&KeywordAbility::Decayed) {
        printed
            .triggered
            .push(mtg_contracts::TriggeredAbility::decayed(0));
    }
    // CR 113.10a, 605.1a: a quoted ability lowers in the resolving quoted
    // frame, its source the token; a mana ability stays one, and a static
    // lowers as a printed static does (CR 111.4).
    for grant in abilities.iter().flatten() {
        let ast::GainedAbility::Quoted(quoted) = grant else {
            return Err(operand("token", "abilities:unquoted"));
        };
        match crate::compose::resolving_quoted(&quoted.ability)? {
            QuotedAbility::Mana(ability) => printed.mana_abilities.push(ability),
            QuotedAbility::Activated(ability) => printed.activated.push(ability),
            QuotedAbility::Triggered(ability) => printed.triggered.push(ability),
            QuotedAbility::Static(lowered) => printed.static_abilities.extend(lowered),
        }
    }
    // CR 604.3a, 208.2a: the creating effect may grant one
    // characteristic-defining ability, which defines both stats the recipe
    // leaves unprinted, as a printed star (0) is defined.
    let mut defined = printed
        .static_abilities
        .iter()
        .filter_map(|a| match &a.effect {
            kir::StaticEffect::DefinePowerToughness { power, toughness } => {
                Some((power, toughness))
            }
            _ => None,
        });
    let (power, toughness) = match (defined.next(), defined.next(), power, toughness) {
        (None, _, power, toughness) => (power, toughness),
        (Some((Some(_), Some(_))), None, None, None) => {
            (Some(kir::Amount::fixed(0)), Some(kir::Amount::fixed(0)))
        }
        _ => return Err(operand("token_stat", "characteristic_defined")),
    };
    let recipe = TokenRecipe {
        name: name.clone(),
        legendary,
        snow,
        kind,
        additional_types: additional_types.to_vec(),
        subtypes: subtypes.clone(),
        all_creature_types,
        colors,
        power,
        toughness,
        labels: crate::compose::token_labels(abilities.as_deref().unwrap_or_default()),
        abilities: printed,
    };
    recipe
        .validate()
        .map_err(|e| unsupported("effects.token", e))?;
    Ok(recipe)
}

/// CR 115.1d, 601.2c: one printed target occurrence. The controller
/// announces one object, or zero if the text allows up to one.
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
pub(crate) fn target_occurrence(
    what: &ast::ObjectRef,
) -> Result<(&ast::ObjectFilter, &str, bool), Failure> {
    let (filter, selection, count, optional) = object_target_occurrence(what)?;
    if count != 1 {
        return Err(operand("target", if optional { "up_to" } else { "count" }));
    }
    Ok((filter, selection, optional))
}

pub(crate) fn object_target_occurrence(
    what: &ast::ObjectRef,
) -> Result<(&ast::ObjectFilter, &str, u32, bool), Failure> {
    let ast::ObjectRef::Target(target) = what else {
        return Err(operand("target", format!("ref_{}", variant(what))));
    };
    let ast::ObjectRefTarget {
        filter,
        count,
        up_to,
        group_constraints,
        random,
        chosen_by,
        selection_id,
    } = &**target;
    for (field, present) in [
        ("up_to", *up_to == Some(false)),
        ("group_constraints", group_constraints.is_some()),
        ("random", random.is_some()),
        ("chosen_by", chosen_by.is_some()),
    ] {
        if present {
            return Err(operand("target", field));
        }
    }
    let count = match &**count {
        ast::Amount::Fixed(n) => u32::try_from(n.value).ok().filter(|n| *n > 0),
        _ => None,
    }
    .ok_or_else(|| operand("target", if up_to.is_some() { "up_to" } else { "count" }))?;
    let selection = selection_id
        .as_deref()
        .ok_or_else(|| operand("target", "selection_id"))?;
    Ok((filter, selection, count, *up_to == Some(true)))
}

/// CR 115.3, 601.2c: one up-to occurrence with one exact filter. Slot zero
/// keeps the archive's selection identity for resolution graph verification.
pub(crate) fn bind_optional_target_group(
    program: &mut SpellProgram,
    slots: &mut BTreeMap<String, u32>,
    what: &ast::ObjectRef,
    reads: &TargetReads<'_>,
) -> Result<Option<u32>, Failure> {
    let Ok((filter, selection, count, true)) = object_target_occurrence(what) else {
        return Ok(None);
    };
    if count == 1 {
        return Ok(None);
    }
    if !(2..=7).contains(&count) || !program.targets.is_empty() {
        return Err(operand("target", "up_to"));
    }
    let (domain, filter) = lower_target_filter(filter, reads)?;
    optional_targets(program, slots, selection, count, domain, filter)?;
    Ok(Some(count))
}

/// CR 115.3: counted optional targets, whether explicit or defined by an action.
pub(crate) fn optional_targets(
    program: &mut SpellProgram,
    slots: &mut BTreeMap<String, u32>,
    selection: &str,
    count: u32,
    domain: TargetDomain,
    filter: PermanentFilter,
) -> Result<(), Failure> {
    if !(1..=7).contains(&count) || !program.targets.is_empty() {
        return Err(operand("target", "up_to"));
    }
    for index in 0..count {
        let identity = if index == 0 {
            selection.to_owned()
        } else {
            format!("{selection}/{index}")
        };
        let slot = bind_target(program, slots, &identity, domain.clone())?;
        program.targets[slot as usize].filter = Some(filter.clone());
        program.targets[slot as usize].announcement.optional = true;
    }
    Ok(())
}

/// CR 601.2c, 608.2b: the permanent criteria of a target. `types` lists
/// alternatives, whereas `ObjectFilter.types` requires every type.
/// A printed conjunction keeps one type in the list and adds predicate
/// atoms for the rest (CR 205.2b). Every other term becomes a
/// predicate conjunct, rechecked with the rest at resolution (CR 608.2b).
/// "Another" (CR 109.2, 201.5) excludes the targeting source; admission
/// limits it to a permanent's ability with one target occurrence.
pub(crate) fn lower_target_filter(
    filter: &ast::ObjectFilter,
    reads: &TargetReads<'_>,
) -> Result<(TargetDomain, PermanentFilter), Failure> {
    let &TargetReads {
        controller,
        context,
        announced,
        ..
    } = reads;
    // Check a shared qualifier before projecting any field onto the permanent arm.
    cross_zone_arms(filter)?;
    const TERMS: [&str; 33] = [
        "attacking",
        "chosen_type",
        "commander",
        "other_than",
        "own",
        "zone",
        "cls",
        "name",
        "not_name",
        "types",
        "all_of",
        "any_of",
        "non_types",
        "supertypes",
        "non_supertypes",
        "subtypes",
        "non_subtypes",
        "colors",
        "non_colors",
        "colorless",
        "monocolored",
        "multicolored",
        "control",
        "controlled_by",
        "status",
        "non_token",
        "with_ability",
        "without_ability",
        "properties",
        "other",
        "counter_constraints",
        "combat_history",
        "zone_change_history",
    ];
    if let Some(field) = present_fields(filter)
        .into_iter()
        .find(|field| !TERMS.contains(field))
    {
        return Err(operand("target_filter", field));
    }
    if filter
        .zone
        .as_deref()
        .is_some_and(|zone| !battlefield(zone))
    {
        return Err(operand("target_filter", "zone"));
    }
    let mut atoms = vec![];
    let mut types = vec![];
    // CR 205.2b: "artifact creature" requires both types. The alternative
    // list keeps one of them (creature when printed) and the rest conjoin.
    let mut conjoined = vec![];
    if filter.types.is_some() {
        let printed = listed(&filter.types, "types")?;
        let mut kinds = printed
            .iter()
            .map(|kind| card_kind(kind, "target_filter"))
            .collect::<Result<Vec<_>, _>>()?;
        if let Some(first) = kinds.iter().position(|k| *k == CardKind::Creature) {
            kinds.swap(0, first);
        }
        let mut kinds = kinds.into_iter();
        types.extend(kinds.next());
        conjoined.extend(kinds.map(|kind| Atom::Type { kind }));
    }
    if !conjoined.is_empty() && filter.all_of.is_some() {
        return Err(operand("target_filter", "types:conjunction"));
    }
    atoms.append(&mut conjoined);
    if let Some(all_of) = &filter.all_of {
        target_alternative_groups(all_of, &mut types, &mut atoms, 0, announced)?;
    }
    if let Some(alternatives) = &filter.any_of {
        lower_target_alternatives(alternatives, &mut types, &mut atoms, announced)?;
    }
    let token = match &filter.cls {
        None => false,
        Some(ast::ObjectFilterCls::Permanent) => false,
        Some(ast::ObjectFilterCls::Token) => true,
        Some(other) => return Err(operand("target_filter", format!("cls:{}", variant(other)))),
    };
    let non_types = filter
        .non_types
        .iter()
        .flatten()
        .map(|kind| card_kind(kind, "target_filter"))
        .collect::<Result<_, _>>()?;
    let non_colors = filter.non_colors.iter().flatten().map(color).collect();
    // CR 109.5, 601.2c, 608.2b: the invocation's controller supplies "you"
    // both when announcing a target and when rechecking it.
    // https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
    let (domain, opponent, bound) = match (&filter.control, &filter.controlled_by) {
        (None, None) => (TargetDomain::BattlefieldPermanent, false, None),
        (Some(ast::ObjectFilterControl::Opponent | ast::ObjectFilterControl::NotYou), None) => {
            (TargetDomain::BattlefieldPermanent, true, None)
        }
        (Some(ast::ObjectFilterControl::You), None) => {
            (TargetDomain::ControlledBattlefieldPermanent, false, None)
        }
        // CR 603.3d, 608.2b: a player the trigger's event bound is frozen
        // with the binding, so announcement and the resolution recheck
        // read the same player. Other bound players stay refused.
        (Some(ast::ObjectFilterControl::ThatPlayer), None) | (None, Some(_)) => {
            let unbound = if filter.control.is_some() {
                "control:that_player"
            } else {
                "controlled_by"
            };
            let player = controller.ok_or_else(|| operand("target_filter", unbound))?;
            let kind = match player {
                PlayerExpr::Is { who } => variant(who),
                other => variant(other),
            };
            // CR 601.2c: a per-player pick's own player is admitted too.
            let pick = matches!(
                player,
                PlayerExpr::Is {
                    who: Ref::PickPlayer
                }
            );
            if !player.is_event_player() && !pick {
                return Err(operand("target_filter", format!("controller:{kind}")));
            }
            let bound = Atom::ControlledBy {
                player: player.clone(),
            };
            (TargetDomain::BattlefieldPermanent, false, Some(bound))
        }
        (Some(other), _) => {
            return Err(operand(
                "target_filter",
                format!("control:{}", variant(other)),
            ));
        }
    };
    let mut tapped = false;
    for status in listed(&filter.status, "status")? {
        match status_atom(status)? {
            Atom::Tapped => tapped = true,
            atom => atoms.push(atom),
        }
    }
    if let Some(defenders) = &filter.attacking {
        atoms.push(attacked_player(defenders, &PlayerExpr::you(context))?);
    }
    let mut properties = target_properties(filter, announced, &reads.measured)?;
    // Stat bounds keep their place at the front of the predicate.
    properties.append(&mut atoms);
    let mut atoms = properties;
    target_characteristic_atoms(filter, &mut atoms)?;
    atoms.extend(name_atoms(filter, "target_filter")?);
    lower_color_cardinality(filter, &mut atoms)?;
    lower_counter_constraints(filter, "target_filter", &mut atoms)?;
    if let Some(history) = &filter.combat_history {
        atoms.push(combat_history(history, "target_filter")?);
    }
    if let Some(history) = &filter.zone_change_history {
        atoms.push(zone_change_history(history, None, "target_filter")?);
    }
    if token {
        atoms.push(Atom::Token);
    }
    if let Some(chosen) = &filter.chosen_type {
        let linked = !crate::references::in_quoted();
        atoms.push(chosen_type_atom(chosen.kind.is_some(), false, linked)?);
    }
    // CR 108.3, 903.3d: ownership and the commander designation are each
    // independent of control. "Target commander" is any player's.
    match filter.own {
        None => {}
        Some(ast::ObjectFilterOwn::You) => atoms.push(Atom::OwnedBy {
            player: PlayerExpr::you(context),
        }),
        Some(owner) => {
            return Err(operand("target_filter", format!("own:{}", owner.as_str())));
        }
    }
    if filter.commander.is_some() {
        atoms.push(Atom::CommanderOf {
            player: PlayerExpr::EachPlayer,
        });
    }
    atoms.extend(bound);
    let other_than_source = match &filter.other_than {
        None => false,
        Some(_) if excludes_this(filter) => true,
        Some(_) => return Err(operand("target_filter", "other_than")),
    };
    match filter.other {
        None if !other_than_source => {}
        None | Some(true) => atoms.push(Atom::IsNot {
            object: kir::Ref::Source,
        }),
        Some(false) => return Err(operand("target_filter", "other:false")),
    }
    // CR 115.4: an untyped "another target" is a damage recipient.
    // CR 109.2, 903.3d: an untyped "commander" is a permanent.
    if types.is_empty()
        && filter.commander.is_none()
        && filter.cls.is_none()
        && filter.subtypes.is_none()
        && filter.all_of.is_none()
        && filter.any_of.is_none()
    {
        return Err(operand("target_filter", "untyped"));
    }
    Ok((
        domain,
        PermanentFilter {
            power: None,
            predicate: (!atoms.is_empty()).then_some(Pred(atoms)),
            types,
            non_types,
            non_colors,
            opponent,
            tapped,
        },
    ))
}

/// CR 205.2b, 608.2b: the `allOf` groups of a target filter. One group of
/// single card types gives the type alternatives; every other group of
/// alternatives is one `AnyOf` conjunct. Battle cards are not admitted
/// (`Atom::permanent_card`), so beside an admitted type a battle
/// alternative names no object (CR 115.1, 310); a damage recipient that
/// names a battle rejects in `bind_printed_target` instead.
fn target_alternative_groups(
    groups: &[ast::ObjectFilter],
    types: &mut Vec<CardKind>,
    atoms: &mut Vec<Atom>,
    depth: usize,
    announced: bool,
) -> Result<(), Failure> {
    if groups.is_empty() || depth > 2 {
        return Err(operand("target_filter", "all_of:group"));
    }
    for group in groups {
        match (
            only_field(group),
            group.any_of.as_deref(),
            group.all_of.as_deref(),
        ) {
            (Some("all_of"), _, Some(inner)) => {
                target_alternative_groups(inner, types, atoms, depth + 1, announced)?
            }
            (Some("any_of"), Some(alternatives), _) => {
                lower_target_alternatives(alternatives, types, atoms, announced)?
            }
            _ => return Err(operand("target_filter", "all_of:group")),
        }
    }
    Ok(())
}

fn lower_target_alternatives(
    alternatives: &[ast::ObjectFilter],
    types: &mut Vec<CardKind>,
    atoms: &mut Vec<Atom>,
    announced: bool,
) -> Result<(), Failure> {
    if alternatives.len() < 2 {
        return Err(operand("target_filter", "any_of:arity"));
    }
    fn single_type(a: &ast::ObjectFilter) -> Option<&str> {
        match (only_field(a), a.types.as_deref()) {
            (Some("types"), Some([kind])) => Some(kind.as_str()),
            _ => None,
        }
    }
    if alternatives.iter().all(|a| single_type(a).is_some()) {
        if !types.is_empty() {
            return Err(operand("target_filter", "all_of:mixed"));
        }
        let mut kinds = vec![];
        for kind in alternatives.iter().filter_map(single_type) {
            match kind {
                "battle" => {}
                kind => kinds.push(card_kind(kind, "target_filter")?),
            }
        }
        if kinds.is_empty() {
            return Err(operand("target_filter", "all_of:unadmitted_types"));
        }
        *types = kinds;
    } else {
        atoms.push(Atom::AnyOf {
            alternatives: alternatives
                .iter()
                .map(|filter| target_alternative(filter, announced))
                .collect::<Result<_, _>>()?,
        });
    }
    Ok(())
}

/// CR 601.2c, 608.2b: the same comparison applies at choice and
/// resolution, including inside an alternative.
/// `measured` holds the caller's reading of each comparison, by position.
fn target_properties(
    filter: &ast::ObjectFilter,
    announced: bool,
    measured: &[Option<Amount>],
) -> Result<Vec<Atom>, Failure> {
    listed(&filter.properties, "properties")?
        .iter()
        .enumerate()
        .map(|(index, property)| {
            filter_property(property, announced).or_else(|_| {
                source_stat(&property.comparison.value)
                    .or_else(|| measured.get(index).cloned().flatten())
                    .ok_or_else(|| operand("target_filter", "properties"))
                    .and_then(|value| measured_property(property, value))
            })
        })
        .collect()
}

/// One alternative inside a target filter, with its own characteristic
/// comparisons and status terms (CR 105, 205, 506.4, 509.1g).
fn target_alternative(filter: &ast::ObjectFilter, announced: bool) -> Result<Pred, Failure> {
    if let Some(field) = present_fields(filter).into_iter().find(|field| {
        !matches!(
            *field,
            "types"
                | "non_types"
                | "status"
                | "colors"
                | "subtypes"
                | "supertypes"
                | "with_ability"
                | "without_ability"
                | "combat_history"
                | "properties"
        )
    }) {
        return Err(operand("target_filter", format!("any_of:{field}")));
    }
    let mut atoms = vec![];
    for kind in listed(&filter.types, "types")? {
        atoms.push(Atom::Type {
            kind: card_kind(kind, "target_filter")?,
        });
    }
    for kind in listed(&filter.non_types, "non_types")? {
        atoms.push(Atom::NotType {
            kind: card_kind(kind, "target_filter")?,
        });
    }
    for status in listed(&filter.status, "status")? {
        atoms.push(status_atom(status)?);
    }
    atoms.extend(target_properties(filter, announced, &[])?);
    target_characteristic_atoms(filter, &mut atoms)?;
    if let Some(history) = &filter.combat_history {
        atoms.push(combat_history(history, "target_filter")?);
    }
    if atoms.is_empty() {
        return Err(operand("target_filter", "any_of:alternative"));
    }
    Ok(Pred(atoms))
}

/// CR 400.7, 603.6a, 700.4: the candidate's own move this turn. An entry
/// onto the battlefield, from anywhere, reads a battlefield candidate; a
/// move from the battlefield to a graveyard reads only a graveyard set,
/// whose printed zone is `graveyard`. One lowering for targets and sets;
/// `name` is the operand that reports a refusal.
pub(crate) fn zone_change_history(
    history: &ast::ObjectFilterZoneChangeHistory,
    graveyard: Option<&ast::ZoneRef>,
    name: &str,
) -> Result<Atom, Failure> {
    use ast::ObjectFilterZoneChangeHistoryEvent as Event;
    use kir::{
        HistoryAggregate, HistoryEvent, HistoryPlayer, HistoryQuery, HistoryWindow, HistoryZone,
    };
    let ast::ObjectFilterZoneChangeHistory {
        event,
        from,
        to,
        controller_at_move,
        during: ast::LitThisTurn::ThisTurn,
    } = history;
    let unsupported = |why: &str| operand(name, format!("zone_change_history:{why}"));
    let route = match (event, graveyard) {
        (Event::Enters, None) => {
            if from.is_some()
                || to.as_deref().is_some_and(|zone| {
                    zone.zone != ast::Zone::Battlefield
                        || zone.position.is_some()
                        || zone.depth.is_some()
                        || zone.owner.is_some()
                })
            {
                return Err(unsupported("route"));
            }
            (HistoryZone::Any, HistoryZone::Battlefield)
        }
        // The candidate sits in its owner's graveyard (CR 404.1), so a
        // printed destination owner must be the set's own.
        (Event::Dies | Event::PutIntoZone, Some(set)) => {
            if !crate::compose::departure(history, set.owner.as_deref()) {
                return Err(unsupported("route"));
            }
            (HistoryZone::Battlefield, HistoryZone::Graveyard)
        }
        (Event::Enters, Some(_)) => return Err(unsupported("route")),
        (Event::Dies | Event::PutIntoZone, None) => return Err(unsupported("departure")),
    };
    if controller_at_move.is_some() {
        return Err(unsupported("controller_at_move"));
    }
    Ok(Atom::History {
        query: Box::new(HistoryQuery {
            window: HistoryWindow::Turn,
            event: HistoryEvent::Move {
                from: route.0,
                to: route.1,
                object: Pred::default(),
                candidate: true,
            },
            player: HistoryPlayer::Any,
            aggregate: HistoryAggregate::Exists {},
        }),
        cmp: kir::Cmp::AtLeast,
        value: Quantity::from(1),
    })
}

/// CR 509.1g–h, 601.2c, 608.2b: read the committed pair in either role;
/// with no counterpart, CR 400.7, 508.1, 509.1: whether the candidate itself
/// attacked or blocked this turn. One lowering for a target and a set;
/// `name` is the operand that reports a refusal.
fn combat_history(history: &ast::ObjectFilterCombatHistory, name: &str) -> Result<Atom, Failure> {
    use ast::{
        ObjectFilterCombatHistory as History, PlayerFilterDamageHistoryWindowDuringDuring as During,
    };
    use kir::{
        HistoryAggregate, HistoryCombatRole, HistoryEvent, HistoryPlayer, HistoryQuery,
        HistoryWindow,
    };

    let unsupported = |why: &str| operand(name, format!("combat_history:{why}"));
    let (role, during, counterpart) = match history {
        History::Blocked(clause) => {
            let ast::ObjectFilterCombatHistoryBlocked { during, attacker } = clause.as_ref();
            (HistoryCombatRole::Blocker, *during, attacker.as_deref())
        }
        History::WasBlocked(clause) => {
            let ast::ObjectFilterCombatHistoryWasBlocked { during, blocker } = clause.as_ref();
            // A "was blocked" with no blocker reads the block, not a
            // declaration of the candidate.
            let Some(blocker) = blocker.as_deref() else {
                return Err(unsupported("unproved_block_relation"));
            };
            (HistoryCombatRole::Attacker, *during, Some(blocker))
        }
        History::Attacked(clause) => {
            let ast::ObjectFilterCombatHistoryAttacked { during, negated } = clause.as_ref();
            if negated.is_some() {
                return Err(unsupported("negated"));
            }
            (HistoryCombatRole::Attacker, *during, None)
        }
    };
    let window = match during {
        During::ThisTurn => HistoryWindow::Turn,
        During::ThisCombat if counterpart.is_some() => HistoryWindow::Combat,
        During::ThisCombat => return Err(unsupported("this_combat")),
    };
    let declared = |counterpart| Atom::History {
        query: Box::new(HistoryQuery {
            window,
            event: HistoryEvent::CombatDeclaration {
                role,
                participant: Pred::default(),
                counterpart,
                defender: None,
                candidate: true,
            },
            player: HistoryPlayer::Any,
            aggregate: HistoryAggregate::Exists {},
        }),
        cmp: kir::Cmp::AtLeast,
        value: Quantity::from(1),
    };
    let Some(counterpart) = counterpart else {
        return Ok(declared(None));
    };
    let ast::ObjectRef::Filter(counterpart) = counterpart else {
        return Err(unsupported("unproved_block_relation"));
    };
    let ast::ObjectRefFilter {
        filter,
        count,
        up_to,
        group_constraints,
        random,
    } = counterpart.as_ref();
    if fixed_count(count) != Some(1)
        || up_to.is_some()
        || group_constraints.is_some()
        || random.is_some()
    {
        return Err(unsupported("unproved_block_relation"));
    }
    Ok(declared(Some(lower_card_filter(filter)?)))
}

/// CR 110.5, 506.4, 509.1g: a permanent's current status term.
fn status_atom(status: &str) -> Result<Atom, Failure> {
    Ok(match status {
        "tapped" => Atom::Tapped,
        "untapped" => Atom::Untapped,
        "attacking" => Atom::Attacking { defender: None },
        "blocking" => Atom::Blocking,
        "unblocked" => Atom::Unblocked,
        "modified" => Atom::Modified,
        "goaded" => Atom::Designated {
            designation: kir::ObjectDesignation::Goaded,
        },
        "monstrous" => Atom::Designated {
            designation: kir::ObjectDesignation::Monstrous,
        },
        other => return Err(operand("target_filter", format!("status:{other}"))),
    })
}

/// Supertype, subtype, color, token and keyword terms, each one conjunct
/// (CR 105, 111.1, 205.3-4, 702).
fn target_characteristic_atoms(
    filter: &ast::ObjectFilter,
    atoms: &mut Vec<Atom>,
) -> Result<(), Failure> {
    for (list, field, legendary, basic) in [
        (
            &filter.supertypes,
            "supertypes",
            Atom::Legendary,
            Atom::Basic,
        ),
        (
            &filter.non_supertypes,
            "non_supertypes",
            Atom::NotLegendary,
            Atom::NotBasic,
        ),
    ] {
        for supertype in listed(list, field)? {
            atoms.push(match supertype.as_str() {
                "legendary" => legendary.clone(),
                "basic" => basic.clone(),
                other => return Err(operand("target_filter", format!("{field}:{other}"))),
            });
        }
    }
    for (list, field, has) in [
        (&filter.subtypes, "subtypes", true),
        (&filter.non_subtypes, "non_subtypes", false),
    ] {
        for subtype in listed(list, field)? {
            if subtype.is_empty()
                || (mtg_contracts::unsupported_rules_subtype(subtype) && subtype != "Saga")
            {
                return Err(operand("target_filter", format!("{field}:{subtype}")));
            }
            let subtype = subtype.clone();
            atoms.push(if has {
                Atom::Subtype { subtype }
            } else {
                Atom::NotSubtype { subtype }
            });
        }
    }
    for c in listed(&filter.colors, "colors")? {
        atoms.push(Atom::Color { color: color(c) });
    }
    match filter.non_token {
        None => {}
        Some(true) => atoms.push(Atom::NotToken),
        Some(false) => return Err(operand("target_filter", "non_token:false")),
    }
    for (list, field, has) in [
        (&filter.with_ability, "with_ability", true),
        (&filter.without_ability, "without_ability", false),
    ] {
        for ability in listed(list, field)? {
            let name = match ability.as_str() {
                "first-strike" => "first strike",
                "double-strike" => "double strike",
                other => other,
            };
            let keyword = spelled::<KeywordAbility>(name)
                .filter(|keyword| kir::target_filter_keyword(*keyword))
                .ok_or_else(|| operand("target_filter", format!("{field}:{ability}")))?;
            atoms.push(if has {
                Atom::Keyword { keyword }
            } else {
                Atom::NotKeyword { keyword }
            });
        }
    }
    Ok(())
}

/// A verb's requirement on an announced object or attached host. The
/// printed filter supplies the target's characteristics.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum TargetRequirement {
    Permanent,
    /// A permanent, a spell, or "spell or permanent" (CR 109.2-b): a verb
    /// that reaches the stack as well as the battlefield. The context names
    /// `you` for a "spell you control" arm (CR 109.5).
    SpellOrPermanent,
    /// A rule needs a creature. The caller cites that rule.
    Creature,
    /// The compiler currently admits only a creature in this operand.
    AdmittedCreature,
    /// A creature or planeswalker, including "target player or planeswalker".
    DamageRecipient,
}

impl TargetRequirement {
    pub(crate) fn noncreature_rejection(self) -> Option<&'static str> {
        match self {
            Self::Permanent | Self::SpellOrPermanent => None,
            Self::Creature => Some("requires_creature"),
            Self::AdmittedCreature => Some("recipient_type_not_admitted"),
            Self::DamageRecipient => Some("damage_recipient_type"),
        }
    }
}

/// What a target's description reads outside its own printed terms.
pub(crate) struct TargetReads<'a> {
    /// The player a printed "that player" or "defending player" resolved
    /// to, when the caller has the block account.
    pub controller: Option<&'a PlayerExpr>,
    pub context: Context,
    /// CR 107.3: a printed X is the announced X; no sentence binds it.
    pub announced: bool,
    /// The event object's stat each printed comparison names ("that spell's
    /// mana value"), by the comparison's position.
    pub measured: Vec<Option<Amount>>,
}

impl TargetReads<'_> {
    pub(crate) fn new(context: Context, announced: bool) -> Self {
        Self {
            controller: None,
            context,
            announced,
            measured: vec![],
        }
    }
}

/// A printed battlefield, with nothing else said about the zone.
pub(crate) fn battlefield(zone: &ast::ZoneRef) -> bool {
    matches!(
        zone,
        ast::ZoneRef {
            zone: ast::Zone::Battlefield,
            position: None,
            depth: None,
            owner: None,
        }
    )
}

/// The zone a target's description prints, once for all of it or the same
/// way on every alternative ("target Dragon creature card or Ugin
/// planeswalker card from your graveyard").
pub(crate) fn target_zone(filter: &ast::ObjectFilter) -> Option<&ast::ZoneRef> {
    if let Some(zone) = filter.zone.as_deref() {
        return Some(zone);
    }
    let (first, rest) = filter.any_of.as_deref()?.split_first()?;
    let zone = first.zone.as_deref()?;
    rest.iter()
        .all(|other| other.zone.as_deref() == Some(zone))
        .then_some(zone)
}

/// CR 601.2c, 608.2b: announce one occurrence with its printed filter and
/// any distinct-target constraint. The requirement checks that filter
/// before binding the slot.
pub(crate) fn bind_printed_target(
    program: &mut SpellProgram,
    slots: &mut BTreeMap<String, u32>,
    what: &ast::ObjectRef,
    requirement: TargetRequirement,
    reads: &TargetReads<'_>,
) -> Result<u32, Failure> {
    let (printed, selection, optional) = target_occurrence(what)?;
    if let TargetRequirement::SpellOrPermanent = requirement
        && let Some((domain, filter)) = spell_or_permanent_target(printed, reads)?
    {
        if optional {
            return Err(operand("target", "cross_zone:optional"));
        }
        let slot = bind_target(program, slots, selection, domain)?;
        let target = &mut program.targets[slot as usize];
        if target.filter.is_some() && target.filter != filter {
            return Err(operand("target_filter", "conflicting"));
        }
        target.filter = filter;
        return Ok(slot);
    }
    // CR 120.1a, 120.3h: a battle is a damage recipient of its own kind.
    // Battle cards are not admitted, so a printed battle alternative is
    // rejected here rather than dropped from the recipient filter.
    if requirement == TargetRequirement::DamageRecipient && names_battle(printed) {
        return Err(operand("damage_recipient", "battle"));
    }
    // CR 115.1, 120.3: "target player or planeswalker" is an entity domain.
    if requirement == TargetRequirement::DamageRecipient
        && !optional
        && printed.or_player == Some(true)
        && present_fields(printed) == ["types", "or_player"]
        && matches!(printed.types.as_deref(), Some([kind]) if kind == "planeswalker")
    {
        return bind_target(
            program,
            slots,
            selection,
            TargetDomain::PlayerOrPlaneswalker,
        );
    }
    // CR 120.3c,e: keep the full printed filter for a damage target that
    // admits planeswalkers. The creature path also reads distinct occurrences.
    let (domain, filter, distinct_from) = if requirement == TargetRequirement::DamageRecipient
        && let Ok((domain, filter)) = lower_target_filter(printed, reads)
        && filter.types.contains(&CardKind::Planeswalker)
        && filter
            .types
            .iter()
            .all(|kind| matches!(kind, CardKind::Creature | CardKind::Planeswalker))
    {
        (domain, filter, None)
    } else {
        let (printed, distinct_from) = other_target_filter(what, slots, printed)?;
        let (domain, filter) = lower_target_filter(&printed, reads)?;
        if !filter.requires_creature()
            && let Some(detail) = requirement.noncreature_rejection()
        {
            return Err(operand("target", detail));
        }
        (domain, filter, distinct_from)
    };
    let slot = bind_object_target(program, slots, selection, domain, optional)?;
    let target = &mut program.targets[slot as usize];
    if target.filter.as_ref().is_some_and(|old| *old != filter) {
        return Err(operand("target_filter", "conflicting"));
    }
    target.filter = Some(filter);
    target.announcement.distinct_from = distinct_from.into_iter().collect();
    Ok(slot)
}

/// The filter or one of its `allOf`/`anyOf` children prints the battle type.
fn names_battle(filter: &ast::ObjectFilter) -> bool {
    filter.types.iter().flatten().any(|kind| kind == "battle")
        || filter
            .all_of
            .iter()
            .chain(&filter.any_of)
            .flatten()
            .any(names_battle)
}

/// CR 109.2–b: a spell, read through the stack target's spell filter
/// (CR 115.1, 608.2b), or a bare spell arm beside a permanent arm. A
/// permanent predicate must belong to the permanent arm; a shared qualifier
/// cannot silently narrow only that arm.
fn spell_or_permanent_target(
    printed: &ast::ObjectFilter,
    reads: &TargetReads<'_>,
) -> Result<Option<(TargetDomain, Option<PermanentFilter>)>, Failure> {
    use ast::ObjectFilterCls::Spell;

    if printed.cls == Some(Spell) && printed.single_target.is_none() {
        let atoms = lower_stack_spell_filter(printed, &PlayerExpr::you(reads.context))?.0;
        return Ok(Some((
            TargetDomain::Stack {
                classes: vec![StackTargetClass::Spell],
                predicate: (!atoms.is_empty()).then_some(Pred(atoms)),
                target_count: None,
            },
            None,
        )));
    }
    let Some(permanent) = cross_zone_arms(printed)? else {
        return Ok(None);
    };
    let (domain, filter) = lower_target_filter(
        permanent,
        &TargetReads {
            controller: reads.controller,
            ..TargetReads::new(reads.context, false)
        },
    )?;
    if domain != TargetDomain::BattlefieldPermanent {
        return Err(operand("target_filter", "cross_zone:permanent_controller"));
    }
    Ok(Some((TargetDomain::StackOrBattlefield, Some(filter))))
}

fn cross_zone_qualifier() -> Failure {
    operand("target_filter", "cross_zone:shared_qualifier")
}

fn cross_zone_arms(printed: &ast::ObjectFilter) -> Result<Option<&ast::ObjectFilter>, Failure> {
    use ast::ObjectFilterCls::{Permanent, Spell};

    let mixed = |branches: &[ast::ObjectFilter]| {
        branches.iter().any(|f| f.cls == Some(Spell))
            && branches.iter().any(|f| f.cls == Some(Permanent))
    };
    let Some(branches) = printed
        .any_of
        .as_deref()
        .filter(|branches| mixed(branches))
        .or_else(|| {
            printed
                .all_of
                .iter()
                .flatten()
                .filter_map(|group| group.any_of.as_deref())
                .find(|branches| mixed(branches))
        })
    else {
        return Ok(None);
    };
    let outer = present_fields(printed);
    if !(outer == ["any_of"]
        || (outer == ["all_of"]
            && matches!(printed.all_of.as_deref(), Some([group]) if present_fields(group) == ["any_of"])))
    {
        return Err(cross_zone_qualifier());
    }
    let [first, second] = branches else {
        return Err(cross_zone_qualifier());
    };
    let (spell, permanent) = if first.cls == Some(Spell) {
        (first, second)
    } else {
        (second, first)
    };
    if present_fields(spell) != ["cls"] || permanent.cls != Some(Permanent) {
        return Err(cross_zone_qualifier());
    }
    Ok(Some(permanent))
}

/// CR 115.3: "other target" can name a distinct occurrence already introduced
/// in this block. Without one, "another" keeps its source restriction.
fn other_target_filter(
    what: &ast::ObjectRef,
    slots: &BTreeMap<String, u32>,
    filter: &ast::ObjectFilter,
) -> Result<(ast::ObjectFilter, Option<u32>), Failure> {
    let mut filter = filter.clone();
    if let Some(prior) = crate::references::distinct_target(what) {
        let slot = slots
            .get(&prior)
            .copied()
            .ok_or_else(|| operand("target_filter", "other:unbound_target"))?;
        filter.other = None;
        return Ok((filter, Some(slot)));
    }
    Ok((filter, None))
}

fn bind_object_target(
    program: &mut SpellProgram,
    slots: &mut BTreeMap<String, u32>,
    selection: &str,
    domain: TargetDomain,
    optional: bool,
) -> Result<u32, Failure> {
    let existing = slots.get(selection).copied();
    if existing.is_none() && program.has_optional_targets() {
        return Err(operand("target", "up_to:mixed_occurrences"));
    }
    let slot = bind_target(program, slots, selection, domain)?;
    let target = &mut program.targets[slot as usize];
    if existing.is_some() && target.announcement.optional != optional {
        return Err(operand("target", "up_to:conflicting_occurrence"));
    }
    target.announcement.optional = optional;
    Ok(slot)
}

/// Cards of one of your zones chosen or selected at resolution.
#[derive(Debug, PartialEq)]
pub(crate) struct ChosenCards {
    pub from: kir::SelectionZone,
    /// The printed characteristics.
    pub filter: Pred,
    pub count: u32,
    /// "Up to": fewer may be chosen.
    pub up_to: bool,
    /// "At random": nobody chooses.
    pub random: bool,
}

/// CR 608.2c-d, 400.1: choose from the proved player's hand or graveyard
/// as the instruction resolves. These cards are never targeted
/// (CR 115.10). `None` when `what` names no filtered card of either zone.
pub(crate) fn chosen_cards(
    what: &ast::ObjectRef,
    owner: &ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner,
) -> Result<Option<ChosenCards>, Failure> {
    let ast::ObjectRef::Filter(chosen) = what else {
        return Ok(None);
    };
    let Some(zone) = chosen.filter.zone.as_deref() else {
        return Ok(None);
    };
    let from = match zone.zone {
        ast::Zone::Hand => kir::SelectionZone::Hand,
        ast::Zone::Graveyard => kir::SelectionZone::Graveyard,
        _ => return Ok(None),
    };
    let reject = |detail: &str| operand("chosen_cards", detail);
    if zone.position.is_some()
        || zone.depth.is_some()
        || zone.owner.as_deref() != Some(owner)
        || chosen.filter.cls != Some(ast::ObjectFilterCls::Card)
    {
        return Err(reject("zone"));
    }
    // CR 608.2d: "at random" from your graveyard is a selection nobody
    // makes, of exactly as many cards as it can.
    let random = chosen.random.is_some();
    if random && (from != kir::SelectionZone::Graveyard || chosen.up_to.is_some()) {
        return Err(reject("random"));
    }
    if chosen.group_constraints.is_some() {
        return Err(reject("group_constraints"));
    }
    let count = match &*chosen.count {
        ast::Amount::Fixed(n) => u32::try_from(n.value)
            .ok()
            .filter(|&n| n > 0 && (from == kir::SelectionZone::Hand || n <= 7)),
        _ => None,
    }
    .ok_or_else(|| reject("count"))?;
    let up_to = match chosen.up_to {
        None => false,
        Some(true) => true,
        Some(false) => return Err(reject("up_to")),
    };
    let mut printed = (*chosen.filter).clone();
    printed.zone = None;
    let permanent = printed.permanent.take();
    let mut predicate = lower_card_filter(&printed)?;
    if permanent.is_some() {
        predicate.0.push(Atom::permanent_card());
    }
    Ok(Some(ChosenCards {
        from,
        filter: predicate,
        count,
        up_to,
        random,
    }))
}

/// CR 601.2c, 608.2b. Bind a graveyard card with the printed ownership
/// and characteristic restrictions.
pub(crate) fn bind_graveyard_target(
    program: &mut SpellProgram,
    slots: &mut BTreeMap<String, u32>,
    what: &ast::ObjectRef,
    own_only: bool,
    reads: &TargetReads<'_>,
) -> Result<u32, Failure> {
    use ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner as Owner;
    let (filter, selection, optional) = target_occurrence(what)?;
    let invalid_filter = || operand("target", "own_graveyard_filter");
    let zone = target_zone(filter)
        .filter(|z| z.zone == ast::Zone::Graveyard && z.position.is_none() && z.depth.is_none())
        .ok_or_else(invalid_filter)?;
    let mut printed = filter.clone();
    // Alternatives that each print "card" and the one zone share both.
    if printed.zone.take().is_none() {
        for alternative in printed.any_of.iter_mut().flatten() {
            if alternative.cls.take() != Some(ast::ObjectFilterCls::Card) {
                return Err(invalid_filter());
            }
            alternative.zone = None;
        }
        printed.cls.get_or_insert(ast::ObjectFilterCls::Card);
    }
    if printed.cls != Some(ast::ObjectFilterCls::Card) {
        return Err(invalid_filter());
    }
    let foreign = match zone.owner.as_deref() {
        Some(Owner::Your) => None,
        Some(Owner::Any) if !own_only => Some(TargetDomain::GraveyardCard {
            opponents_only: false,
        }),
        Some(Owner::AnOpponent) if !own_only => Some(TargetDomain::GraveyardCard {
            opponents_only: true,
        }),
        _ => return Err(invalid_filter()),
    };
    // CR 400.7e: only the account's proved successor can be excluded
    // here. A grant has a separate source scope (CR 113.10).
    let successor = kir::EventObjectRole::ZoneChangeSuccessor;
    let exclude_successor = printed.other == Some(true)
        && !crate::references::in_quoted()
        && crate::references::other(filter).and_then(|r| r.event_object_role()) == Some(successor);
    if exclude_successor {
        printed.other = None;
    }
    let permanent = printed.permanent.take();
    let requires_multicolored = printed.multicolored.take();
    // CR 601.2c, 608.2b: the comparisons a permanent target takes. A fixed
    // one keeps its place among the card's own terms.
    let compared = target_properties(&printed, reads.announced, &reads.measured)?;
    let mut measured = compared.into_iter();
    let mut dynamic = vec![];
    if let Some(properties) = &mut printed.properties {
        properties.retain(|property| {
            let atom = measured.next();
            let fixed = lower_fixed_property(property).is_ok();
            dynamic.extend(atom.filter(|_| !fixed));
            fixed
        });
        if properties.is_empty() {
            printed.properties = None;
        }
    }
    let mut predicate = lower_linked_card_filter(&printed)?;
    if exclude_successor {
        predicate.0.push(Atom::IsNot {
            object: Ref::EventObject { role: successor },
        });
    }
    predicate.0.extend(dynamic);
    if let Some(required) = requires_multicolored {
        if !required {
            return Err(invalid_filter());
        }
        predicate.0.push(Atom::multicolored());
    }
    if permanent.is_some() {
        predicate.0.push(Atom::permanent_card());
    }
    let domain = if let Some(domain) = foreign {
        domain
    } else if predicate.0.contains(&Atom::Type {
        kind: CardKind::Creature,
    }) {
        TargetDomain::OwnGraveyardCreatureCard
    } else {
        TargetDomain::OwnGraveyardCard
    };
    // Preserve the existing wire shape for unqualified cards and type-only
    // alternatives. Everything else keeps its exact conjunction.
    let simple = if permanent.is_none()
        && present_fields(filter)
            .iter()
            .all(|field| matches!(*field, "cls" | "zone" | "types" | "all_of"))
    {
        match (filter.types.as_deref(), filter.all_of.as_deref()) {
            (None, None) => Some(vec![]),
            (Some([kind]), None) => Some(vec![card_kind(kind, "target_filter")?]),
            (None, Some(group)) => type_alternatives(group, "target_filter").ok(),
            _ => None,
        }
    } else {
        None
    };
    let criteria = match simple {
        Some(kinds) if kinds.is_empty() || domain == TargetDomain::OwnGraveyardCreatureCard => None,
        Some(kinds) => Some(PermanentFilter::any().with_types(kinds)),
        None => Some(PermanentFilter {
            predicate: Some(predicate),
            ..PermanentFilter::any()
        }),
    };
    let already_bound = slots.contains_key(selection);
    let slot = bind_object_target(program, slots, selection, domain, optional)?;
    let target = &mut program.targets[slot as usize];
    if already_bound && target.filter != criteria {
        return Err(operand("target_filter", "conflicting"));
    }
    target.filter = criteria;
    Ok(slot)
}

/// CR 107.1: a positive fixed number.
pub(crate) fn fixed_positive_amount(amount: &ast::Amount) -> Result<Quantity, Failure> {
    match amount {
        ast::Amount::Fixed(n) if n.value > 0 && u32::try_from(n.value).is_ok() => {
            Ok(Quantity::from(n.value))
        }
        ast::Amount::Fixed(_) => Err(operand("amount", "fixed:range")),
        other => Err(operand("amount", variant(other))),
    }
}

/// CR 613.4c: a fixed signed power or toughness change.
pub(crate) fn signed_fixed(value: &ast::SignedAmount) -> Result<Quantity, Failure> {
    let ast::SignedAmount { sign, amount } = value;
    let ast::Amount::Fixed(n) = &**amount else {
        return Err(operand("signed_amount", variant(&**amount)));
    };
    let value = u32::try_from(n.value)
        .map(i64::from)
        .map_err(|_| operand("signed_amount", "fixed:range"))?;
    Ok(Quantity::from(match **sign {
        ast::SignedAmountSign::N1 => value,
        ast::SignedAmountSign::Minus1 => -value,
    }))
}

pub(crate) fn lower_other_casts_mana_value(
    sum: &ast::AmountCastManaValueSum,
    _context: Context,
) -> Result<Amount, Failure> {
    match (&*sum.who, &*sum.excluding) {
        (ast::PlayerRef::You(_), ast::ObjectRef::This(this)) if this.noun == "spell" => {
            Ok(kir::HistoryQuery {
                window: kir::HistoryWindow::Turn,
                player: kir::HistoryPlayer::Controller,
                event: kir::HistoryEvent::Cast {
                    filter: kir::HistoryCast {
                        exclude_invocation: true,
                        ..kir::HistoryCast::default()
                    },
                },
                aggregate: kir::HistoryAggregate::Sum {
                    field: kir::HistoryField::ManaValue {},
                },
            }
            .amount())
        }
        _ => Err(operand("amount", "cast_mana_value_sum:scope")),
    }
}

pub(crate) fn fixed_product(factors: Vec<Amount>) -> Result<Amount, Failure> {
    if factors.len() < 2 {
        return Err(operand("amount", "product:arity"));
    }
    let mut factor = Quantity::from(1);
    let mut of = None;
    for value in factors {
        match value {
            Amount::Fixed { value } if !value.is_negative() => factor.multiply(&value),
            value if of.is_none() => of = Some(value),
            _ => return Err(operand("amount", "product:several_dynamic_factors")),
        }
    }
    Ok(match of {
        Some(of) if factor == Quantity::from(1) => of,
        Some(of) if factor > Quantity::zero() => Amount::Times {
            factor,
            of: Box::new(of),
        },
        _ => Amount::Fixed { value: factor },
    })
}

/// CR 400.2, 402.3, 608.2h: count objects matching a public filter, or the
/// size of your hand. The engine never counts filtered hidden cards.
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
pub(crate) fn lower_count(count: &ast::AmountCount, context: Context) -> Result<Amount, Failure> {
    lower_count_with(&count.of, context, None, |filter| {
        lower_filter(filter, context)
    })
}

pub(crate) fn lower_count_with(
    of: &ast::ObjectFilter,
    context: Context,
    resolved_owner: Option<PlayerExpr>,
    lower: impl FnOnce(&ast::ObjectFilter) -> Result<Pred, Failure>,
) -> Result<Amount, Failure> {
    use ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner as Owner;
    if let Some(departures) = crate::compose::departures(of)? {
        return Ok(departures);
    }
    let mut filter = of.clone();
    let zone = match filter.zone.take().as_deref() {
        None
        | Some(ast::ZoneRef {
            zone: ast::Zone::Battlefield,
            owner: None,
            depth: None,
            position: None,
        }) => kir::ZoneExpr::Battlefield,
        Some(ast::ZoneRef {
            zone: ast::Zone::Graveyard,
            owner,
            depth: None,
            position: None,
        }) => match owner.as_deref() {
            Some(Owner::Your) => kir::ZoneExpr::Graveyard {
                of: PlayerExpr::you(context),
            },
            Some(Owner::Any | Owner::EachPlayer | Owner::AllPlayers) => kir::ZoneExpr::Graveyards,
            _ => kir::ZoneExpr::Graveyard {
                of: resolved_owner.ok_or_else(|| operand("amount", "count:graveyard_owner"))?,
            },
        },
        Some(ast::ZoneRef {
            zone: ast::Zone::Hand,
            owner,
            depth: None,
            position: None,
        }) => kir::ZoneExpr::Hand {
            of: if owner.as_deref() == Some(&Owner::Your) {
                PlayerExpr::you(context)
            } else {
                resolved_owner.ok_or_else(|| operand("amount", "count:hand_owner"))?
            },
        },
        Some(other) => return Err(operand("amount", format!("count:{}", variant(&other.zone)))),
    };
    if zone != kir::ZoneExpr::Battlefield {
        if filter.cls == Some(ast::ObjectFilterCls::Card) {
            filter.cls = None;
        }
        if matches!(zone, kir::ZoneExpr::Hand { .. }) && !present_fields(&filter).is_empty() {
            return Err(operand("amount", "count:filtered_hand"));
        }
    }
    // The account answers for the printed filter's nodes (CR 608.2c).
    let filter = crate::references::copied(of, filter);
    Ok(Amount::Count {
        set: SetExpr::Matching {
            zone,
            filter: lower(&filter)?,
        },
    })
}

/// CR 608.2h: "[N] for each [filter]" is N times the number of objects the
/// filter matches as the step is performed, counted once. A filter term
/// outside the count tables, or an object reference ("for each creature
/// destroyed this way"), rejects.
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
pub(crate) fn lower_for_each(
    for_each: &ast::ObjectFilter,
    per_object: &ast::Amount,
    context: Context,
) -> Result<Amount, Failure> {
    lower_each_filter(for_each, per_object, context)
}

pub(crate) fn lower_each_filter(
    printed: &ast::ObjectFilter,
    per_object: &ast::Amount,
    context: Context,
) -> Result<Amount, Failure> {
    let factor = match per_object {
        ast::Amount::Fixed(n) if n.value > 0 && u32::try_from(n.value).is_ok() => n.value,
        _ => return Err(operand("forEach", "per_object_amount")),
    };
    // CR 205.3a, 608.2h: a board object with either listed subtype
    // contributes one member, even when it has both.
    let mut filter = printed.clone();
    let any = filter.any_of.take();
    let filter = crate::references::copied(printed, filter);
    // CR 109.1: "for each other [permanent]" in a permanent's own ability
    // excludes its source; the exclusion is proven before lowering.
    let board = filter
        .zone
        .as_deref()
        .is_none_or(|zone| zone.zone == ast::Zone::Battlefield);
    let count = match crate::compose::departures(printed)? {
        Some(departures) => departures,
        None => lower_count_with(&filter, context, None, |filter| {
            let mut pred = if board {
                board_filter(filter, context, false)?
            } else {
                lower_filter(filter, context)?
            };
            if let Some(alternatives) = any {
                if alternatives.is_empty()
                    || alternatives
                        .iter()
                        .any(|item| only_field(item) != Some("subtypes"))
                {
                    return Err(operand("filter", "any_of"));
                }
                pred.0.push(Atom::AnyOf {
                    alternatives: alternatives
                        .iter()
                        .map(lower_card_filter)
                        .collect::<Result<_, _>>()?,
                });
            }
            Ok(pred)
        })?,
    };
    Ok(if factor == 1 {
        count
    } else {
        Amount::Times {
            factor: Quantity::from(factor),
            of: Box::new(count),
        }
    })
}

/// CR 107.3, 608.2h: the sentence binding "where X is [a number]" as the
/// amount each step that reads X evaluates when it is performed: a count
/// of a public set, the greatest power, toughness or mana value among
/// permanents, or your devotion (CR 700.5). A count announced at casting,
/// another player's referent or any other quantity rejects by name.
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
pub(crate) fn lower_x_binding(
    bindings: &[ast::SentenceBindingsItem],
    context: Context,
    vars: &crate::compose::vars::VarIds,
) -> Result<Option<kir::Amount>, Failure> {
    let [binding] = bindings else {
        return if bindings.is_empty() {
            Ok(None)
        } else {
            Err(operand("bindings", "several"))
        };
    };
    // The archive binds only X (`LitX`); decoding has already proved it.
    let ast::LitX::X = binding.variable;
    if binding.as_of.is_some() {
        return Err(operand("bindings", "as_of"));
    }
    match &*binding.value {
        ast::Amount::Count(count) => lower_count(count, context).map(Some),
        amount @ ast::Amount::CounterCount(_) => source_counter_amount(amount).map(Some),
        ast::Amount::AttributeExtremum(extremum) => {
            lower_greatest(extremum, context, vars.bind().id(), "bindings", |filter| {
                lower_filter(filter, context)
            })
            .map(Some)
        }
        ast::Amount::Devotion(devotion) => lower_devotion(devotion, context).map(Some),
        // CR 102.3: "the number of opponents you have".
        ast::Amount::OpponentCount(count) if matches!(*count.who, ast::PlayerRef::You(_)) => {
            Ok(Some(Amount::CountPlayers {
                players: PlayerExpr::opponents(context),
            }))
        }
        ast::Amount::PlayerCount(count) => lower_player_count(count, context, vars).map(Some),
        // CR 208.3, 202.3: the source's own power, toughness or mana value
        // as the reading step is performed.
        amount @ ast::Amount::Attribute(_) => source_stat(amount)
            .map(Some)
            .ok_or_else(|| operand("bindings", "attribute")),
        amount @ (ast::Amount::CastCount(_)
        | ast::Amount::LifeChange(_)
        | ast::Amount::ManaSpent(_)
        | ast::Amount::PlayerActionCount(_)) => lower_history_amount(amount, "bindings").map(Some),
        other => Err(operand("bindings", variant(other))),
    }
}

/// CR 208.3, 202.3: "this creature's power", toughness or mana value: the
/// source's own stat, current or last known.
fn source_stat(amount: &ast::Amount) -> Option<Amount> {
    match measured_attribute(amount)? {
        (ast::ObjectRef::SelfObject(_) | ast::ObjectRef::This(_), stat) => Some(Amount::StatOf {
            object: Ref::Source,
            stat,
        }),
        _ => None,
    }
}

/// CR 208.3, 202.3: an object's power, toughness or mana value.
pub(crate) fn measured_attribute(amount: &ast::Amount) -> Option<(&ast::ObjectRef, kir::Stat)> {
    use ast::PropertyConstraintProperty as Property;
    let ast::Amount::Attribute(attribute) = amount else {
        return None;
    };
    let stat = match attribute.attribute {
        Property::Power => kir::Stat::Power,
        Property::Toughness => kir::Stat::Toughness,
        Property::ManaValue => kir::Stat::ManaValue,
        _ => return None,
    };
    Some((&attribute.of, stat))
}

/// CR 119.3, 601.2h, 903.8: a number read from committed history
/// ([`crate::compose::history_amount`]), or its refusal under `kind`.
pub(crate) fn lower_history_amount(amount: &ast::Amount, kind: &str) -> Result<Amount, Failure> {
    match crate::compose::history_amount(amount) {
        Ok(Some(query)) => Ok(query.amount()),
        Ok(None) => Err(operand(kind, variant(amount))),
        Err(reason) => Err(operand(kind, reason)),
    }
}

/// CR 208.1, 202.3, 608.2h: the greatest current stat in a public set.
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
pub(crate) fn lower_greatest(
    extremum: &ast::AmountAttributeExtremum,
    context: Context,
    var: u32,
    operand_kind: &str,
    lower: impl FnOnce(&ast::ObjectFilter) -> Result<Pred, Failure>,
) -> Result<Amount, Failure> {
    if extremum.extremum != ast::AmountAttributeExtremumExtremum::Maximum {
        return Err(operand(operand_kind, "attribute_extremum:minimum"));
    }
    let Amount::Count {
        set:
            set @ SetExpr::Matching {
                zone: kir::ZoneExpr::Battlefield,
                ..
            },
    } = lower_count_with(&extremum.among, context, None, lower)?
    else {
        return Err(operand(operand_kind, "attribute_extremum:zone"));
    };
    let stat = match extremum.attribute {
        ast::ObjectFilterImplicitComparisonAttribute::Power => kir::Stat::Power,
        ast::ObjectFilterImplicitComparisonAttribute::Toughness => kir::Stat::Toughness,
        ast::ObjectFilterImplicitComparisonAttribute::ManaValue => kir::Stat::ManaValue,
    };
    Ok(Amount::greatest_stat_of(var, set, stat))
}

pub(crate) fn lower_devotion(
    devotion: &ast::AmountDevotion,
    context: Context,
) -> Result<Amount, Failure> {
    if !matches!(*devotion.who, ast::PlayerRef::You(_)) {
        return Err(operand("bindings", "devotion:player"));
    }
    let colors = match &*devotion.colors {
        ast::AmountDevotionColors::Array((a,)) => vec![color(a)],
        ast::AmountDevotionColors::Array2((a, b)) => vec![color(a), color(b)],
        ast::AmountDevotionColors::Choice(_) => {
            return Err(operand("bindings", "devotion:chosen"));
        }
    };
    Ok(Amount::Devotion {
        player: PlayerExpr::you(context),
        colors,
    })
}
/// CR 109.5, 119.3: the player a step names. "You" is the controller of
/// this kind of stack object. A pronoun ("that player", "they") is the block
/// account's to resolve, so it is not lowered here.
pub(crate) fn lower_player_ref(
    program: &mut SpellProgram,
    slots: &mut BTreeMap<String, u32>,
    who: ast::PlayerRef,
    context: Context,
) -> Result<PlayerExpr, Failure> {
    match who {
        ast::PlayerRef::You(_) => Ok(PlayerExpr::you(context)),
        ast::PlayerRef::EachOpponent(_) => Ok(PlayerExpr::opponents(context)),
        ast::PlayerRef::TargetPlayer(target) => match *target {
            ast::PlayerRefTargetPlayer {
                count: None,
                up_to: None,
                random: None,
                selection_id: Some(id),
            } => Ok(PlayerExpr::target(bind_target(
                program,
                slots,
                &id,
                TargetDomain::AnyPlayer,
            )?)),
            _ => Err(operand("player", "target_player:qualified")),
        },
        other => Err(operand("player", variant(&other))),
    }
}

/// CR 400.3, 401.4: a destination zone the move verbs perform.
/// CR 400.3, 401.4: the top or bottom of the object's owner's library.
pub(crate) fn lower_zone_destination(zone: &ast::ZoneRef) -> Result<kir::Destination, Failure> {
    match zone.clone() {
        ast::ZoneRef {
            zone: ast::Zone::Library,
            position: Some(ast::ObjectFilterZoneChangeHistoryFromZoneRefPosition::Top),
            depth: None,
            owner: Some(owner),
        } if matches!(
            *owner,
            ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner::ItsOwner
        ) =>
        {
            Ok(kir::Destination::OwnerLibraryTop)
        }
        ast::ZoneRef {
            zone: ast::Zone::Library,
            position: Some(ast::ObjectFilterZoneChangeHistoryFromZoneRefPosition::Bottom),
            depth: None,
            owner: Some(owner),
        } if matches!(
            *owner,
            ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner::ItsOwner
        ) =>
        {
            Ok(kir::Destination::OwnerLibraryBottom)
        }
        other => Err(operand("destination", variant(&other.zone))),
    }
}

/// The archive spellings of a player filter's present fields, in spelling
/// order. The destructure is exhaustive, so a new filter field must be named
/// here before any count can read it.
pub(crate) fn player_filter_fields(filter: &ast::PlayerFilter) -> Vec<&'static str> {
    let ast::PlayerFilter {
        all_of,
        attack_history,
        attacking_player,
        cast_history,
        chose_option,
        controls,
        counter_constraints,
        damage_history,
        event_results,
        friend_or_foe,
        hand_size,
        life_change,
        life_total,
        other,
        other_than,
        preceding_action,
        searched,
        voted_for,
        zone_change_history,
    } = filter;
    [
        ("allOf", all_of.is_some()),
        ("attackHistory", attack_history.is_some()),
        ("attackingPlayer", attacking_player.is_some()),
        ("castHistory", cast_history.is_some()),
        ("choseOption", chose_option.is_some()),
        ("controls", controls.is_some()),
        ("counterConstraints", counter_constraints.is_some()),
        ("damageHistory", damage_history.is_some()),
        ("eventResults", event_results.is_some()),
        ("friendOrFoe", friend_or_foe.is_some()),
        ("handSize", hand_size.is_some()),
        ("lifeChange", life_change.is_some()),
        ("lifeTotal", life_total.is_some()),
        ("other", other.is_some()),
        ("otherThan", other_than.is_some()),
        ("precedingAction", preceding_action.is_some()),
        ("searched", searched.is_some()),
        ("votedFor", voted_for.is_some()),
        ("zoneChangeHistory", zone_change_history.is_some()),
    ]
    .into_iter()
    .filter_map(|(name, present)| present.then_some(name))
    .collect()
}

/// Decode a printed object operand (test fixtures spell operands as JSON).
#[cfg(test)]
pub(crate) fn object(what: &serde_json::Value) -> Result<ast::ObjectRef, Failure> {
    typed(what, "object")
}

/// An "all"/"each" set operand.
pub(crate) fn is_set(what: &ast::ObjectRef) -> bool {
    matches!(what, ast::ObjectRef::All(_) | ast::ObjectRef::Each(_)) || rest_of_pick(what)
}

/// "The rest" while an enclosing random pick binds its pool.
fn rest_of_pick(what: &ast::ObjectRef) -> bool {
    matches!(what, ast::ObjectRef::Rest(rest)
        if matches!(rest.as_ref(), ast::ObjectRefRest { of: None, exclude: None }))
        && CHOSEN.with_borrow(|chosen| matches!(chosen, Some((_, Chosen::Pool(_), _))))
}

pub(crate) fn is_other_creature(subject: &Subject<'_>) -> bool {
    matches!(subject, Subject::Filter(filter, 1) if filter.properties.is_none()
        && filter.other == Some(true)
        && strings(&filter.types) == ["creature"]
        && filter.control.is_none()
        && filter.non_token != Some(true)
        && strings(&filter.non_subtypes).is_empty())
}

/// CR 122.1, 608.2h: "[N for each | the number of] [kind] counter(s) on
/// this [permanent]", read as the verb is performed. Other recipients,
/// "any" kinds and totals reject.
pub(crate) fn source_counter_amount(amount: &ast::Amount) -> Result<kir::Amount, Failure> {
    let (factor, count) = match amount {
        ast::Amount::CounterCount(count) => (1, &**count),
        ast::Amount::Product(product) => match product.factors.as_slice() {
            [ast::Amount::Fixed(n), ast::Amount::CounterCount(count)]
                if n.value > 0 && u32::try_from(n.value).is_ok() =>
            {
                (n.value, &**count)
            }
            _ => return Err(operand("amount", "product")),
        },
        other => return Err(operand("amount", variant(other))),
    };
    let of = lower_counter_amount(count, |on| {
        if crate::references::names_source(on) {
            Ok(Ref::Source)
        } else {
            Err(operand("amount", "counter_count:recipient"))
        }
    })?;
    Ok(if factor == 1 {
        of
    } else {
        kir::Amount::Times {
            factor: Quantity::from(factor),
            of: Box::new(of),
        }
    })
}

pub(crate) fn lower_counter_amount(
    count: &ast::AmountCounterCount,
    resolve: impl FnOnce(&ast::ObjectRef) -> Result<Ref, Failure>,
) -> Result<Amount, Failure> {
    let ast::AmountCounterCount { counter, on, total } = count;
    use ast::ObjectFilterCounterConstraintsItemCounter as Counter;
    let counter = match (&**counter, total) {
        (Counter::CounterSpec(spec), None) => Some(object_counter_kind(&spec.r#type)?),
        (Counter::Any, _) => None,
        _ => return Err(operand("amount", "counter_count:kind")),
    };
    let ast::AmountCounterCountOn::ObjectRef(on) = &**on else {
        return Err(operand("amount", "counter_count:player"));
    };
    Ok(Amount::CountersOn {
        object: resolve(on)?,
        counter,
    })
}

/// CR 122.1: the permanent counter kinds whose rules the engine executes.
pub(crate) fn object_counter_kind(name: &str) -> Result<kir::CounterKind, Failure> {
    match name {
        "+1/+1" => Ok(kir::CounterKind::PlusOnePlusOne),
        "-1/-1" => Ok(kir::CounterKind::MinusOneMinusOne),
        // CR 122.1b: a keyword counter grants exactly its keyword; the
        // kernel check admits only keywords whose grant the runtime executes.
        name @ ("flying" | "first strike" | "double strike" | "deathtouch" | "haste"
        | "hexproof" | "indestructible" | "lifelink" | "menace" | "reach" | "trample"
        | "vigilance") => Ok(kir::CounterKind::Keyword {
            keyword: spelled(name)
                .ok_or_else(|| unsupported("effects.steps", "verb:put-counters:counter_kind"))?,
        }),
        "stun" => Ok(kir::CounterKind::Stun),
        "lore" => Ok(kir::CounterKind::Lore),
        "level" => Ok(kir::CounterKind::Level),
        "time" => Ok(kir::CounterKind::Time),
        "shield" => Ok(kir::CounterKind::Shield),
        "finality" => Ok(kir::CounterKind::Finality),
        name if kir::plain_counter_name(name) => Ok(kir::CounterKind::Named { name: name.into() }),
        _ => Err(unsupported(
            "effects.steps",
            "verb:put-counters:counter_kind",
        )),
    }
}
