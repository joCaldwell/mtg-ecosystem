//! Compositional lowering: one ability block at a time.
//!
//! The only lowering pipeline: every printed block is lowered independently
//! from its complete typed AST by small tables (`costs`, `events`,
//! `keywords`) plus the shared step lowerer, and the resulting definition is
//! admitted only by `mtg_contracts::composition`.
//!
//! Invariants: the exact archived source and AST hashes; the normalized
//! line/aggregate mirror; complete typed decoding with unknown fields
//! rejected; and an explicit rejection whenever a clause, operand or
//! reference is not consumed. Nothing here reads a card
//! name, an Oracle identity or a profile.
//!
//! CR 113.1-113.3, 602.1, 603.1, 608.2 (pinned 2026-11-06).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use vars::VarIds;

mod activation_restrictions;
mod alternate_spell;
mod anchor_words;
#[cfg(test)]
mod antecedent_tests;
pub(crate) mod attached_player;
mod block_account;
mod class;
mod clauses;
pub(crate) mod condition;
mod conditional_mana;
pub(crate) mod control;
pub(crate) mod costs;
mod events;
#[cfg(test)]
mod exiled_read_tests;
mod fuse;
mod inspection;
pub(crate) mod keywords;
pub(crate) mod linked_exile;
mod modal;
mod opening_hand;
#[cfg(test)]
mod opening_hand_tests;
mod printed;
mod printed_alternative;
mod printed_keywords;
pub(crate) mod probe;
#[cfg(test)]
mod quoted_trigger_tests;
#[cfg(test)]
mod repeat_tests;
pub(super) mod resolution_triggers;
mod room;
mod sagas;
#[cfg(test)]
mod tests;
pub(crate) mod turn_facts;
pub(crate) use turn_facts::{
    departure, departures, history_amount, player_history, reads_player_history,
};
pub(crate) mod vars;
#[cfg(test)]
mod vote_tests;

/// Facts about the printed card that block tables may consult. A table never
/// sees sibling blocks, so a row cannot depend on the rest of the card.
pub(super) struct Card<'a> {
    pub kind: CardKind,
    pub additional_types: &'a [CardKind],
    pub subtypes: &'a [String],
    /// CR 709.5j: the door this face is, on a Room.
    pub door: Option<kir::SplitHalf>,
}
impl Card<'_> {
    /// CR 301.5, 303.4: an Equipment is attached as equipment and an Aura as
    /// an enchantment, including an Aura with kindred creature types.
    pub fn attaches_as(&self, kind: ast::ObjectRefVariant29Ref) -> bool {
        match kind {
            ast::ObjectRefVariant29Ref::Enchanted => self
                .kind
                .supports_aura(self.additional_types, self.subtypes),
            ast::ObjectRefVariant29Ref::Equipped => self.subtypes == ["Equipment"],
        }
    }
    /// The attachment subtype among others (a Clue Equipment, a reconfigure
    /// creature), outside the reviewed sole-subtype rows.
    pub fn attaches_among_others(&self, kind: ast::ObjectRefVariant29Ref) -> bool {
        self.subtypes.len() > 1 && self.subtypes.iter().any(|s| *s == attachment_subtype(kind))
    }
    fn has_type(&self, kind: CardKind) -> bool {
        self.kind == kind || self.additional_types.contains(&kind)
    }
}

/// CR 301.5a, 303.4b: the attachment a printed status names, read through
/// the archive's own spelling of the two attachment words.
pub(crate) fn attachment_status(status: &str) -> Option<ast::ObjectRefVariant29Ref> {
    use ast::ObjectRefVariant29Ref as K;
    [K::Equipped, K::Enchanted]
        .into_iter()
        .find(|kind| kind.as_str() == status)
}

/// CR 301.5, 303.4: the subtype of a permanent attached as "equipped"
/// (an Equipment) or "enchanted" (an Aura).
pub(crate) fn attachment_subtype(kind: ast::ObjectRefVariant29Ref) -> &'static str {
    match kind {
        ast::ObjectRefVariant29Ref::Equipped => "Equipment",
        ast::ObjectRefVariant29Ref::Enchanted => "Aura",
    }
}

/// CR 301.5, 303.4: a static's "equipped" names an Equipment's host and
/// "enchanted" an Aura's. The lowered scope reads only the source's
/// attachment, so a printed word that names the other kind is rejected.
fn attachment_words(card: &Card<'_>, ability: &ast::Ability) -> Result<(), Failure> {
    let mut mismatched = false;
    ability.visit_operands(|_, node| {
        if let ast::AbilityNode::Object(ast::ObjectRef::Variant29(host)) = node {
            mismatched |= !card
                .subtypes
                .iter()
                .any(|s| s == attachment_subtype(host.r#ref));
        }
    });
    if mismatched {
        return Err(unsupported("static", "static:attachment-kind"));
    }
    Ok(())
}

/// CR 207.2c: an ability word has no rules meaning, but it is printed. An
/// empty annotation, or one the block does not open with, is an archive
/// defect rather than something to ignore.
fn ability_word<'a>(word: &Option<String>, line: &'a str) -> Result<&'a str, Failure> {
    let Some(word) = word else {
        return Ok(line);
    };
    line.strip_prefix(&format!("{word} \u{2014} "))
        .filter(|_| !word.trim().is_empty())
        .ok_or_else(|| unsupported("abilities.abilityWord", "empty or unprinted annotation"))
}

/// CR 207.2c: the ability word a player sees for an ability that functions
/// from hand or graveyard, the only zones it names an ability in.
fn shown_name(word: &Option<String>, zone: FunctioningZone) -> Option<String> {
    matches!(zone, FunctioningZone::Hand | FunctioningZone::Graveyard)
        .then(|| word.clone())
        .flatten()
}

/// A typed ability can carry additional fields that the block tables do
/// not consume; keep their rejection at the ability header.
fn check_block_fields(fields: &[(&str, bool)]) -> Result<(), Failure> {
    match fields.iter().find(|(_, present)| *present) {
        Some((field, _)) => Err(unsupported(
            "compose.block",
            format!("unread ability field {field}"),
        )),
        None => Ok(()),
    }
}

/// Where a static's quoted abilities lower: the static's block, its
/// installed tree and printed line, and the block's variable ids.
struct QuotedSite<'a> {
    card: &'a Card<'a>,
    resolution: &'a resolution::Resolution,
    block: usize,
    tree: &'a ast::Ability,
    /// The static's printed (pre-canonical) typed block.
    typed: &'a ast::Ability,
    line: &'a SourceLine,
    vars: &'a VarIds,
}

/// CR 113.10a: a quoted ability a static grants, lowered inside the quoted
/// frame (`references::quoted`): its source is the object that has it, and
/// the card's name in it is the grantor (CR 201.5a).
/// - A mana ability (CR 605.1a) is a complete mana ability with no
///   activation instructions or restriction; its "you" and its tap cost name
///   the recipient, so no card-specific source predicate applies.
/// - Any other activated ability (CR 602.1) lowers as a printed activation
///   does, checked against its own quoted text. Sorcery timing is its one
///   admitted restriction (CR 602.5d); one that needs use rows or a
///   condition rejects by name.
///
/// Any other quoted form rejects by name.
fn quoted_ability(ability: &ast::Ability, site: &QuotedSite<'_>) -> Result<QuotedAbility, Failure> {
    crate::references::quoted(|| quoted_frame(ability, site))
}

thread_local! {
    /// CR 113.10a, 611.2c: the block's resolving quoted grants, lowered at
    /// the block's site ([`ResolvingQuotes::install`]), by their typed
    /// ability. A lowerer may read a registered copy of a step
    /// (`references::Copied`), so a quote is found by value, not address.
    static RESOLVING: std::cell::RefCell<Vec<(ast::Ability, Result<QuotedAbility, Failure>)>> =
        const { std::cell::RefCell::new(Vec::new()) };
    /// CR 111.3-111.4: the printed text of each quote of the one token the
    /// block creates ([`clauses::TokenQuotes`]), set and dropped with
    /// `RESOLVING`.
    static TOKEN_QUOTES: std::cell::RefCell<Option<clauses::TokenQuotes>> =
        const { std::cell::RefCell::new(None) };
}

/// The labels of a token recipe whose quoted abilities are `grants`.
pub(crate) fn token_labels(grants: &[ast::GainedAbility]) -> Option<SourceLabels> {
    TOKEN_QUOTES.with(|quotes| clauses::token_labels(quotes.borrow().as_ref()?, grants))
}

/// The block's resolving quoted grants while it lowers; dropped with it.
struct ResolvingQuotes;

fn quoted_abilities(grants: &[ast::GainedAbility]) -> impl Iterator<Item = &ast::Ability> {
    grants.iter().filter_map(|grant| match grant {
        ast::GainedAbility::Quoted(quoted) => Some(&*quoted.ability),
        _ => None,
    })
}

impl ResolvingQuotes {
    /// Lowers each quoted ability a resolving "gains" or "becomes … with"
    /// step of the block grants, or a token it creates has (CR 111.3), innermost first, so a
    /// quote's own resolving grants are lowered before it. Two equal quotes
    /// in one block are refused by name: a copy could not tell which one it
    /// reads.
    fn install(site: &QuotedSite<'_>) -> Self {
        let mut quotes = vec![];
        site.tree.visit_steps(|_, effect| {
            let grants = match effect {
                ast::Effect::GainAbilities(e) => &e.abilities,
                ast::Effect::GetEmblem(e) => &e.abilities,
                ast::Effect::ModifyCharacteristics(e) => {
                    use ast::ResolvingCharacteristicModifier as M;
                    for m in &e.modifiers {
                        if let M::Abilities(m) = m {
                            quotes.extend(quoted_abilities(&m.abilities));
                        }
                    }
                    return;
                }
                ast::Effect::CreateToken(e) => match &*e.token {
                    ast::TokenSpec::SpecifiedTokenSpec(spec) => match &spec.abilities {
                        Some(abilities) => abilities,
                        None => return,
                    },
                    _ => return,
                },
                _ => return,
            };
            quotes.extend(quoted_abilities(grants));
        });
        RESOLVING.with(|lowered| lowered.borrow_mut().clear());
        for ability in quotes.into_iter().rev() {
            let repeated = RESOLVING.with(|lowered| {
                let mut lowered = lowered.borrow_mut();
                let found = lowered.iter_mut().find(|(quote, _)| quote == ability);
                found.map(|(_, result)| {
                    *result = Err(unsupported(
                        "effects.steps",
                        "verb:gain-abilities:quoted:repeated",
                    ));
                })
            });
            if repeated.is_none() {
                let quote = resolving_quote(ability, site);
                RESOLVING.with(|lowered| lowered.borrow_mut().push((ability.clone(), quote)));
            }
        }
        TOKEN_QUOTES.with(|quotes| *quotes.borrow_mut() = clauses::token_quotes(site));
        Self
    }
}

impl Drop for ResolvingQuotes {
    fn drop(&mut self) {
        RESOLVING.with(|lowered| lowered.borrow_mut().clear());
        TOKEN_QUOTES.with(|quotes| *quotes.borrow_mut() = None);
    }
}

/// CR 113.10a, 611.2c: a quoted ability a resolving step grants lowers as
/// a static's does, in the resolving quoted frame. A grant or emblem
/// refuses a lowered mana ability by name; a token keeps it (CR 111.3,
/// 605.1a).
fn resolving_quote(
    ability: &ast::Ability,
    site: &QuotedSite<'_>,
) -> Result<QuotedAbility, Failure> {
    crate::references::resolving_quoted(|| quoted_frame(ability, site))
}

/// CR 114.4, 111.3, 113.6: a quoted static ability, which an emblem's or a
/// token's creation admits; it lowers as a printed static does, a
/// characteristic-defining power and toughness included (CR 604.3a). A
/// quote inside it, or a keyword it grants that is a triggered or
/// activated ability, is refused by name.
fn quoted_static(
    ability: &ast::AbilityStatic,
    site: &QuotedSite<'_>,
) -> Result<Vec<mtg_contracts::StaticAbility>, Failure> {
    let ast::AbilityStatic {
        ability_word: None,
        effect,
    } = ability
    else {
        return Err(unsupported("static", "static:quoted:ability-word"));
    };
    if let Some(cda) = crate::rules::characteristic_pt(effect) {
        return cda.map(|cda| vec![cda]);
    }
    let quoted = |_: &ast::Ability| Err(unsupported("static", "static:quoted:nested-quote"));
    let keyword = |grant: &ast::GainedAbility, affects: &kir::Scope| match granted_keyword(
        grant,
        affects,
        site.block as u32,
        site,
    )? {
        None => Ok(None),
        Some(_) => Err(unsupported("static", "static:quoted:keyword-ability")),
    };
    let cause = |trigger: &ast::Trigger| match events::pattern(site.card, trigger)? {
        (event, None) => Ok(event),
        (_, Some(_)) => Err(unsupported(
            "static",
            "static:additional-triggers:gated-cause",
        )),
    };
    lower_static(
        effect,
        &StaticSite {
            quoted: &quoted,
            keyword: &keyword,
            block: site.block as u32,
            cause: &cause,
        },
    )
}

/// The lowered quoted ability a resolving step of the block grants.
pub(crate) fn resolving_quoted(ability: &ast::Ability) -> Result<QuotedAbility, Failure> {
    RESOLVING
        .with(|lowered| {
            let lowered = lowered.borrow();
            let found = lowered.iter().find(|(quote, _)| quote == ability);
            found.map(|(_, result)| result.clone())
        })
        .unwrap_or_else(|| {
            Err(unsupported(
                "effects.steps",
                "verb:gain-abilities:quoted:unlowered",
            ))
        })
}

fn quoted_frame(ability: &ast::Ability, site: &QuotedSite<'_>) -> Result<QuotedAbility, Failure> {
    let quoted = || unsupported("static", "static:modifier:grant:quoted");
    if let ast::Ability::Static(ability) = ability {
        return quoted_static(ability, site).map(QuotedAbility::Static);
    }
    if let ast::Ability::Triggered(triggered) = ability {
        return quoted_trigger(triggered, ability, site).map(QuotedAbility::Triggered);
    }
    let immediate = is_mana_activation(ability)?;
    let ast::Ability::Activated(activated) = ability else {
        return Err(quoted());
    };
    let ast::AbilityActivated {
        restriction,
        ability_word: None,
        costs,
        effects,
        cost_modifications: None,
        variable_constraints: None,
        variable_definitions: None,
        payment_restriction: None,
        keyword: None,
        permission: None,
    } = activated.as_ref()
    else {
        return Err(quoted());
    };
    if modal::declared(effects) {
        return Err(quoted());
    }
    let peeled = control::peel(effects)?;
    if !peeled.is_plain() {
        return Err(quoted());
    }
    if immediate {
        if restriction.is_some() {
            return Err(quoted());
        }
        let mana = lower_mana_ability(costs, &peeled.sentences, None, site.block, None)?
            .ok_or_else(quoted)?;
        return Ok(QuotedAbility::Mana(mana));
    }
    let restricted = || unsupported("static", "static:modifier:grant:quoted:restriction");
    let (timing, restriction) =
        activation_restrictions::lower(restriction.as_deref(), &|_| Err(restricted()))?;
    if restriction.is_some() {
        return Err(restricted());
    }
    let path = quoted_path(ability, site)?;
    let printed = quoted_costs(path, site, costs)?;
    let lowered = activation(
        costs,
        &peeled.sentences,
        timing,
        site.block,
        printed,
        site.vars,
    )?;
    site.resolution
        .quoted_target_slots(site.block, path, ability, &lowered.program.targets)?;
    let ability = lowered;
    let mut env = control_env(
        Context::Activated,
        ability.functioning_zone,
        &ability.program.targets,
        None,
    );
    env.granted = true;
    control::admitted(&peeled, &ability.program.instructions, &env)?;
    Ok(QuotedAbility::Activated(ability))
}

/// CR 113.10a, 603.1: a quoted triggered ability lowers as a printed
/// trigger does, at its path in the static's account, and functions on the
/// battlefield. What the holder's own trigger cannot represent rejects by
/// name:
/// - an ability word, an intervening "if" (CR 603.4), a limit (its use row
///   is keyed by printed index), a modal body, or a turn window or ordinal;
/// - an event naming the card (the grantor, CR 201.5a) or its attachment:
///   the trigger's source is the holder, so neither reads the grantor;
/// - an event that does not function on the battlefield (a cast of the
///   source, mana spent).
fn quoted_trigger(
    triggered: &ast::AbilityTriggered,
    ability: &ast::Ability,
    site: &QuotedSite<'_>,
) -> Result<TriggeredAbility, Failure> {
    let reject = |what: &str| {
        unsupported(
            "static",
            format!("static:modifier:grant:quoted:trigger:{what}"),
        )
    };
    let ast::AbilityTriggered {
        ability_word,
        condition,
        trigger: event,
        effects,
        limit,
        variable_constraints,
        action_limit,
    } = triggered;
    if ability_word.is_some() {
        return Err(reject("ability_word"));
    }
    if condition.is_some() {
        return Err(reject("intervening_if"));
    }
    if limit.is_some() {
        return Err(reject("limit"));
    }
    if variable_constraints.is_some() || action_limit.is_some() {
        return Err(reject("fields"));
    }
    if modal::declared(effects) {
        return Err(reject("modal"));
    }
    let taken = event.clone().take_modifiers(false);
    if taken.during.is_some() || taken.occurrence.is_some() {
        return Err(reject("event_modifier"));
    }
    let path = quoted_path(ability, site)?;
    let mut named = None;
    ability.visit_operands(|at, node| {
        if !(at == "/trigger" || at.starts_with("/trigger/")) {
            return;
        }
        match node {
            ast::AbilityNode::Object(ast::ObjectRef::SelfObject(_)) => {
                named.get_or_insert("grantor_subject");
            }
            ast::AbilityNode::Object(ast::ObjectRef::Variant29(_)) => {
                named.get_or_insert("attachment");
            }
            _ => {}
        }
    });
    if let Some(what) = named {
        return Err(reject(what));
    }
    let peeled = control::peel_at(effects, path)?;
    let modifiers = ast::TriggerModifiers::default();
    let lower = |sentences: &[ast::Sentence]| {
        trigger(
            site.card,
            (event, None),
            &modifiers,
            sentences,
            None,
            site.block,
            site.vars,
        )
    };
    let mut lowered = lower(&peeled.sentences)?;
    // CR 603.8: a state trigger is only ever printed.
    let Some(pattern) = lowered.condition.event() else {
        return Err(reject("state"));
    };
    if lowered.functioning_zone != FunctioningZone::Battlefield
        || pattern
            .alternatives()
            .any(|event| matches!(event, EventPattern::ManaSpent { .. }))
    {
        return Err(reject("functioning_zone"));
    }
    // CR 303.4: the holder is never the Aura, so an event reading the
    // source's attachment checks as a non-attachment source's would.
    if mtg_contracts::kir::check_event(pattern, false, false).is_err()
        || pattern.alternatives().any(|event| {
            event
                .object()
                .is_some_and(|pred| pred.is_ref(Ref::AttachedTo))
        })
    {
        return Err(reject("attachment"));
    }
    let control_site = control::Site {
        resolution: site.resolution,
        index: site.block,
        typed: site.typed,
        context: Context::Triggered,
        optional_placement: None,
        vars: site.vars,
        trigger: None,
    };
    control::apply(
        &peeled,
        &control_site,
        (&mut lowered.program.instructions, &lowered.program.targets),
        0,
        |prefix| Ok(lower(prefix)?.program.instructions),
    )?;
    site.resolution
        .quoted_target_slots(site.block, path, ability, &lowered.program.targets)?;
    let mut env = control_env(
        Context::Triggered,
        lowered.functioning_zone,
        &lowered.program.targets,
        lowered.condition.event(),
    );
    env.granted = true;
    control::admitted(&peeled, &lowered.program.instructions, &env)?;
    // CR 603.7c, 603.12: a granted creator makes only a delayed trigger
    // that captures nothing or its own tokens.
    if mtg_contracts::kir::granted_creator_refused(&lowered.program) {
        return Err(reject("delayed"));
    }
    Ok(lowered)
}

/// CR 113.10, 702.1: a keyword a static grants that is a triggered or
/// activated ability, lowered as its printed instance is ([`keywords::granted`]) for
/// the recipients `affects` names, and spelled in the static's own line
/// where the grant starts. A keyword that is also a marker keyword
/// (flanking, CR 702.25a) keeps the marker's lowering.
fn granted_keyword(
    grant: &ast::GainedAbility,
    affects: &kir::Scope,
    label: u32,
    site: &QuotedSite<'_>,
) -> Result<Option<kir::GrantedAbility>, Failure> {
    let ast::GainedAbility::Keyword(g) = grant else {
        return Ok(None);
    };
    if g.keyword.keyword == mtg_contracts::SQUAD_COST {
        return Err(unsupported("keyword", "keyword:squad:external-grant"));
    }
    let ast::GainedAbilityKeyword {
        keyword,
        protection_attachment_exception: None,
        cost_definition: None,
    } = &**g
    else {
        return Ok(None);
    };
    let marker = KeywordAbility::deserialize(serde::de::value::StrDeserializer::<
        serde::de::value::Error,
    >::new(&keyword.keyword));
    if marker.is_ok() {
        return Ok(None);
    }
    let holder = keywords::Holder::recipients(affects, site.card);
    let Some((ability, spelling)) = keywords::granted(holder, keyword, label)? else {
        return Ok(None);
    };
    let unlocated = || unsupported("static", "static:modifier:grant:keyword:unlocated");
    let paths = crate::resolution::AbilityPaths::operands(site.tree);
    let start = site
        .line
        .node_starts
        .iter()
        .find(|(path, _)| {
            matches!(paths.node(path), Some(ast::AbilityNode::GainedAbility(found))
                if std::ptr::eq(found, grant))
        })
        .and_then(|(_, start)| *start)
        .ok_or_else(unlocated)?;
    let rest = site.line.text.get(start..).ok_or_else(unlocated)?;
    let spelled = rest
        .get(..spelling.len())
        .is_some_and(|printed| printed.eq_ignore_ascii_case(&spelling))
        && rest[spelling.len()..]
            .chars()
            .next()
            .is_none_or(|next| matches!(next, ' ' | ',' | '.'));
    if !spelled {
        return Err(unsupported(
            "static",
            format!("static:modifier:grant:keyword:{}:printed", keyword.keyword),
        ));
    }
    Ok(Some(ability))
}

fn quoted_unlocated() -> Failure {
    unsupported("static", "static:modifier:grant:quoted:unlocated")
}

/// The path of a quoted ability in the static's installed tree.
fn quoted_path<'a>(ability: &ast::Ability, site: &QuotedSite<'a>) -> Result<&'a str, Failure> {
    let paths = crate::resolution::AbilityPaths::new(site.tree);
    site.line
        .node_starts
        .keys()
        .find(|path| {
            paths
                .ability(path)
                .is_some_and(|found| std::ptr::eq(found, ability))
        })
        .map(String::as_str)
        .ok_or_else(quoted_unlocated)
}

/// CR 113.10a, 602.1a: scope cost evidence to the quoted ability's path
/// and measure its spans from the first byte inside the quotation marks.
fn quoted_costs<'a>(
    path: &'a str,
    site: &QuotedSite<'a>,
    original: &'a [ast::Cost],
) -> Result<costs::PrintedCosts<'a>, Failure> {
    let unlocated = quoted_unlocated;
    let start = site
        .line
        .node_starts
        .get(path)
        .copied()
        .flatten()
        .ok_or_else(unlocated)?;
    let rest = site.line.text.get(start..).ok_or_else(unlocated)?;
    let rest = rest.strip_prefix('"').unwrap_or(rest);
    Ok(costs::PrintedCosts {
        text: &rest[..rest.find('"').ok_or_else(unlocated)?],
        line: site.line,
        original,
        path,
        offset: site.line.text.len() - rest.len(),
    })
}

fn direct_sentences(effects: &[ast::Sentence]) -> Result<(), Failure> {
    effects.iter().try_for_each(direct_sentence)
}

/// A direct sentence has no control positioning, fallback or unresolved scope.
fn direct_sentence(sentence: &ast::Sentence) -> Result<(), Failure> {
    let ast::Sentence {
        condition: _,
        condition_kind: _,
        condition_position,
        steps: _,
        otherwise,
        bindings: _,
        after_conditional,
    } = sentence;
    let field = if after_conditional.is_some() {
        "afterConditional"
    } else if condition_position.is_some() {
        "conditionPosition"
    } else if otherwise.is_some() {
        "otherwise"
    } else {
        return Ok(());
    };
    Err(unsupported(
        "compose.step",
        format!(
            "unknown field `{field}`, expected one of `condition`, `conditionKind`, `bindings`, `steps`"
        ),
    ))
}

fn core_sentence(
    steps: Vec<ast::Effect>,
    bindings: Option<Vec<ast::SentenceBindingsItem>>,
) -> Result<ast::Sentence, Failure> {
    Ok(ast::Sentence {
        condition: None,
        condition_kind: None,
        condition_position: None,
        steps,
        otherwise: None,
        bindings,
        after_conditional: None,
    })
}

/// Sentence conditions have no block table row; the shared step lowerer
/// would reject them later, but reject here with a stable reason. X
/// bindings ("where X is ...") lower in the shared step lowerer, as do a vote's
/// result sentences after it, which the vote lowerer proves (CR 701.38a).
fn plain_sentences(effects: &[ast::Sentence]) -> Result<(), Failure> {
    let voted = |index: usize, s: &ast::Sentence| {
        matches!(s.condition.as_deref(), Some(ast::Condition::VoteResult(_)))
            && s.otherwise.is_none()
            && effects[..index]
                .iter()
                .any(|earlier| matches!(earlier.steps.last(), Some(ast::Effect::Vote(_))))
    };
    if effects.iter().enumerate().any(|(index, s)| {
        (s.condition.is_some() || s.condition_kind.is_some() || s.otherwise.is_some())
            && !voted(index, s)
    }) {
        return Err(unsupported(
            "compose.effects",
            "conditional sentence outside the block tables",
        ));
    }
    Ok(())
}

/// Lower one block's sentences together, in printed order (CR 608.2c).
fn append_effects(
    program: &mut SpellProgram,
    sentences: &[ast::Sentence],
    block: usize,
    slots: &mut BTreeMap<String, u32>,
    context: Context,
    scope: impl Into<Scope>,
    vars: &VarIds,
) -> Result<(), Failure> {
    plain_sentences(sentences)?;
    append_spell_effects(program, sentences, block, slots, scope, context, vars)
}

/// CR 608.2c, 118.12: append a spell's peeled core sentences to `program`
/// with `lower`, then nest them under their control (`control::apply`),
/// never reaching the instructions before them. A non-modal spell's block
/// and each chosen mode of a modal spell lower here. Returns the first
/// instruction appended.
fn lower_controlled(
    program: &mut SpellProgram,
    slots: &mut BTreeMap<String, u32>,
    peeled: &control::Peeled<'_>,
    site: &control::Site<'_>,
    lower: impl Fn(
        &mut SpellProgram,
        &mut BTreeMap<String, u32>,
        &[ast::Sentence],
    ) -> Result<(), Failure>,
) -> Result<usize, Failure> {
    let (before, before_slots) = (program.clone(), slots.clone());
    let base = before.instructions.len();
    lower(program, slots, &peeled.sentences)?;
    let instructions = (&mut program.instructions, &program.targets[..]);
    control::apply(peeled, site, instructions, base, |prefix| {
        let (mut scratch, mut scratch_slots) = (before.clone(), before_slots.clone());
        lower(&mut scratch, &mut scratch_slots, prefix)?;
        Ok(scratch.instructions.split_off(base))
    })?;
    Ok(base)
}

fn activation(
    costs: &[ast::Cost],
    effects: &[ast::Sentence],
    timing: SpellTiming,
    block: usize,
    printed: costs::PrintedCosts<'_>,
    vars: &VarIds,
) -> Result<ActivatedAbility, Failure> {
    let mut ability = activation_header(costs, timing, printed)?;
    let own_zone = own_card_zone(effects);
    if let Some(zone) = own_zone {
        if ability.functioning_zone != FunctioningZone::Battlefield {
            return Err(unsupported(
                "compose.cost",
                "own-card move with a zone cost",
            ));
        }
        ability.functioning_zone = zone;
    }
    append_effects(
        &mut ability.program,
        effects,
        block,
        &mut BTreeMap::new(),
        Context::Activated,
        Scope {
            own_zone_source: own_zone.is_some(),
            counter_x: costs.iter().any(crate::rules::removes_x_counters),
            ..Scope::default()
        },
        vars,
    )?;
    if own_zone.is_some() && !ability.moves_own_zone_card() {
        return Err(unsupported("compose.effects", "graveyard ability shape"));
    }
    Ok(ability)
}

/// CR 113.6m: a triggered ability moving its own card "from your
/// graveyard" functions there, except an Aura's host-departure trigger,
/// which functions on the battlefield and finds the card the Aura became
/// (CR 400.7f, 603.6e).
pub(crate) fn graveyard_source(pattern: &kir::EventPattern, effects: &[ast::Sentence]) -> bool {
    own_card_zone(effects) == Some(FunctioningZone::Graveyard) && !pattern.host_departs()
}

/// CR 113.6m: an ability whose effect moves its own card "from your
/// graveyard" or "from your hand" functions from that zone; `None` when no
/// step names one, or steps name both.
pub(crate) fn own_card_zone(effects: &[ast::Sentence]) -> Option<FunctioningZone> {
    let mut zones = effects
        .iter()
        .flat_map(|sentence| &sentence.steps)
        .filter_map(|step| {
            let (what, from) = match step {
                ast::Effect::MoveZone(movement) => (&movement.what, &movement.from),
                ast::Effect::ReturnToHand(movement) => (&movement.what, &movement.from),
                _ => return None,
            };
            let from = from.as_deref()?;
            if !crate::references::names_source(what) {
                None
            } else if costs::your_graveyard(from) {
                Some(FunctioningZone::Graveyard)
            } else if costs::your_hand(from) {
                Some(FunctioningZone::Hand)
            } else {
                None
            }
        });
    let first = zones.next()?;
    zones.all(|zone| zone == first).then_some(first)
}

fn activation_header(
    costs: &[ast::Cost],
    timing: SpellTiming,
    printed: costs::PrintedCosts<'_>,
) -> Result<ActivatedAbility, Failure> {
    costs::printed(costs, printed)?;
    let (cost, functioning_zone, hybrid_mana, x_mana) = match costs::source_zone(costs)? {
        Some((cost, zone)) => (cost, zone, vec![], 0),
        None => {
            let (cost, hybrid, x) = costs::announced_terms(costs)?;
            (cost, FunctioningZone::Battlefield, hybrid, x)
        }
    };
    Ok(ActivatedAbility {
        keyword: None,
        name: None,
        x_mana,
        hybrid_mana,
        modal: None,
        cost_changes: vec![],
        functioning_zone,
        restriction: None,
        cost,
        program: SpellProgram::instructions(timing),
    })
}

/// CR 603.2: a triggered ability's event, intervening clause and effects.
/// "[event] during your turn" (CR 102.1, 500.1) lowers the event without
/// the window, then requires the controller to be the active player. "Your/
/// their Nth [filtered] spell or card each turn" lowers the event without
/// the ordinal, then attaches it to the cast, draw, life-gain, cycle or surveil
/// pattern it counts; any other qualified event, period or count rejects by
/// name.
fn trigger(
    card: &Card<'_>,
    event: (&ast::Trigger, Option<FunctioningZone>),
    modifiers: &ast::TriggerModifiers,
    effects: &[ast::Sentence],
    condition: Option<(&ast::Condition, &[crate::resolution::RefEntry])>,
    block: usize,
    vars: &VarIds,
) -> Result<TriggeredAbility, Failure> {
    // CR 603.8: a state trigger names no event to qualify.
    if let ast::Trigger::State(state) = event.0 {
        return state_trigger(event.0, state, modifiers, effects, condition, block, vars);
    }
    let your_turn = match modifiers.during {
        None => false,
        Some(ast::TurnOwner::Your) => true,
        Some(_) => return Err(unsupported("compose.block", "trigger:window:during")),
    };
    let reject =
        |detail: &str| unsupported("compose.block", format!("trigger:occurrence:{detail}"));
    let occurrence = modifiers
        .occurrence
        .as_deref()
        .map(|occurrence| -> Result<_, Failure> {
            let ast::TriggerAnyOfOccurrence {
                ordinal,
                period: ast::LitTurn::Turn,
                per,
            } = occurrence;
            let nth = u32::try_from(*ordinal)
                .ok()
                .filter(|n| (1..=4).contains(n))
                .ok_or_else(|| reject("ordinal"))?;
            Ok((nth, matches!(per, Some(ast::LitPlayer::Player))))
        })
        .transpose()?;
    let mut ability = trigger_event(card, event, effects, condition, block, vars)?;
    let TriggerCondition::Event {
        your_turn: window,
        pattern,
        match_if,
        ..
    } = &mut ability.condition
    else {
        return Err(invalid("abilities.trigger", "event trigger lowered without its event"));
    };
    *window = your_turn;
    let Some((nth, per_player)) = occurrence else {
        return Ok(ability);
    };
    if match_if.is_some() {
        return Err(reject("event_gated"));
    }
    let cast = matches!(pattern, EventPattern::Cast { .. });
    let player = match pattern {
        EventPattern::Cast { caster, .. } => caster,
        EventPattern::Draws { player }
        | EventPattern::GainsLife { player }
        | EventPattern::Discards { player, .. }
        | EventPattern::KeywordAction {
            subject: mtg_contracts::kir::ActionSubject::Player(player),
            ..
        } => player,
        other => return Err(reject(other.reporting_key())),
    };
    // "The Nth spell of a turn" includes every caster. Per-player
    // wording names the event player, even when a different seat observes.
    let selection = match player {
        _ if per_player => kir::HistoryPlayer::EventPlayer,
        PlayerExpr::EachPlayer if cast => kir::HistoryPlayer::Any,
        p if p.is_you() => kir::HistoryPlayer::EventPlayer,
        _ => return Err(reject("player")),
    };
    let query = kir::HistoryQuery::event_prefix(pattern, selection)
        .ok_or_else(|| reject(pattern.reporting_key()))?;
    *match_if = Some(query.compare(kir::Cmp::Exactly, i64::from(nth).into()));
    Ok(ability)
}

/// CR 603.8: a state trigger of a permanent ("When this has four or more
/// page counters on it, ..."). Its condition is read as a static rule's is,
/// over the current game with its controller as "you"; it has no event, so
/// its effects read no event role. A turn window, ordinal, grouping,
/// intervening "if" or any other printed field rejects by name.
fn state_trigger(
    trigger: &ast::Trigger,
    state: &ast::TriggerState,
    modifiers: &ast::TriggerModifiers,
    effects: &[ast::Sentence],
    intervening: Option<(&ast::Condition, &[crate::resolution::RefEntry])>,
    block: usize,
    vars: &VarIds,
) -> Result<TriggeredAbility, Failure> {
    let reject = |what: &str| unsupported("compose.block", format!("trigger:state:{what}"));
    if let Some(field) = trigger.first_unread_field(&["condition"]) {
        return Err(reject(field));
    }
    if modifiers.during.is_some() || modifiers.occurrence.is_some() || modifiers.grouped {
        return Err(reject("modifier"));
    }
    if intervening.is_some() {
        return Err(reject("intervening_if"));
    }
    let condition = TriggerCondition::State {
        condition: crate::rules::state_trigger_condition(&state.condition)?,
    };
    let mut program = SpellProgram::instructions(SpellTiming::Instant);
    triggered_effects(&condition, None, effects, block, &mut program, vars)?;
    Ok(TriggeredAbility {
        chapter: None,
        modal: None,
        functioning_zone: FunctioningZone::Battlefield,
        condition,
        program,
    })
}

/// The zones one printed triggered ability lowers for, an ability each
/// ([`events::zones`], CR 113.6): `None` alone when one ability holds the
/// whole event. The abilities of a split line would each count a printed
/// limit apart, so such a line rejects by name.
fn trigger_zones(
    card: &Card<'_>,
    trigger: &ast::Trigger,
    limited: bool,
) -> Result<Vec<Option<FunctioningZone>>, Failure> {
    let zones = events::zones(card, trigger);
    if zones.len() < 2 {
        return Ok(vec![None]);
    }
    if limited {
        return Err(unsupported("compose.block", "trigger:split_zones:limit"));
    }
    Ok(zones.into_iter().map(Some).collect())
}

/// The base event ([`events::pattern`]), or its alternatives that function
/// from the given zone, its intervening clause ([`events::intervening`]) and
/// the ability's effects, lowered once against that event (CR 603.2, 603.4).
/// A discard of this card triggers from the graveyard (CR 702.29c).
fn trigger_event(
    card: &Card<'_>,
    (trigger, zone): (&ast::Trigger, Option<FunctioningZone>),
    effects: &[ast::Sentence],
    condition: Option<(&ast::Condition, &[crate::resolution::RefEntry])>,
    block: usize,
    vars: &VarIds,
) -> Result<TriggeredAbility, Failure> {
    // CR 603.2: a printed "while" is part of the event, read as it occurs
    // ([`events::pattern`]). The rules core keeps one condition read at the
    // event, so a gate never stands beside an intervening "if".
    // CR 605.1a: a printed "if it isn't a mana ability" is the event's own
    // non-mana reading, not a second read.
    let normalized =
        condition.and_then(|(clause, _)| crate::resolution::non_mana_trigger(trigger, clause));
    let (trigger, condition) = match &normalized {
        Some(trigger) => (trigger, None),
        None => (trigger, condition),
    };
    let (mut pattern, match_if) = events::pattern(card, trigger)?;
    if let Some(zone) = zone {
        pattern = events::in_zone(&pattern, zone)
            .ok_or_else(|| invalid("abilities.trigger", "no alternative in this zone"))?;
    }
    if pattern.casts_source() && crate::references::effects_read_cast_source() {
        return Err(trigger_field("cast", "source_read"));
    }
    if match_if.is_some() && condition.is_some() {
        return Err(unsupported(
            "compose.block",
            "trigger:event_gated:intervening_if",
        ));
    }
    // CR 603.4: the clause is read against the event; a clause no row reads
    // rejects after the effects, so an effect rejection names the effect.
    let intervening = condition
        .map(|(clause, refs)| {
            let leaf = |path: &str, clause: &ast::Condition| {
                Ok(turn_facts::entry_mana(Some(trigger), refs, path, clause)
                    .or_else(|| turn_facts::trigger_cast(&pattern, refs, path, clause))
                    .map(|check| check.query.compare(check.cmp, check.value)))
            };
            events::intervening(clause, &pattern, Some(&leaf))
        })
        .transpose();
    let functioning_zone = pattern.functioning_zone().ok_or_else(|| {
        unsupported(
            "abilities.trigger",
            "alternatives differ in functioning zone",
        )
    });
    // CR 113.6m: an effect moving this card "from your graveyard".
    let graveyard = graveyard_source(&pattern, effects);
    let object_effect = match effects {
        [sentence] => events::object_effect(&pattern, sentence, block)?,
        _ => None,
    };
    let condition = TriggerCondition::Event {
        pattern,
        intervening_if: intervening.as_ref().ok().cloned().flatten(),
        match_if,
        once_each_turn: false,
        action_once_each_turn: false,
        your_turn: false,
    };
    let mut program = SpellProgram::instructions(SpellTiming::Instant);
    if let Some(pump) = object_effect {
        program.instructions.push(pump);
    } else {
        let clause = intervening.as_ref().ok().and_then(Option::as_ref);
        triggered_effects(&condition, clause, effects, block, &mut program, vars)?;
    }
    intervening?;
    let functioning_zone = functioning_zone?;
    let mut ability = TriggeredAbility {
        chapter: None,
        modal: None,
        functioning_zone,
        condition,
        program,
    };
    if graveyard {
        ability.functioning_zone = FunctioningZone::Graveyard;
        if !ability.moves_own_graveyard_card() {
            return Err(unsupported("compose.effects", "graveyard ability shape"));
        }
    }
    Ok(ability)
}

/// "This ability triggers only once each turn" (CR 603.2): the one printed
/// limit, at most one triggering per source incarnation each turn. Other
/// counts or periods reject by name.
fn trigger_limit(limit: Option<&ast::TriggerLimit>) -> Result<bool, Failure> {
    match limit {
        None => Ok(false),
        Some(ast::TriggerLimit {
            maximum: 1,
            period: ast::TriggerLimitPeriod::Turn,
        }) => Ok(true),
        Some(_) => Err(unsupported("compose.block", "trigger:limit:period")),
    }
}

/// CR 113.6, 603.7a: refuse the default battlefield zone on a spell card.
/// A delayed trigger must be created by resolution.
/// CR 603.2c: a grouped event capped at once each turn has the same first
/// occurrence as its per-object form. A condition or an event subject read
/// can distinguish the occurrences and precludes that fold.
/// CR 603.2h: "Do this only once each turn" limits the trigger's one
/// optional action; a payment ("you may pay ... If you do") is not yet an
/// indicated action.
fn finish_printed_trigger(
    ability: &mut TriggeredAbility,
    (once, action_once): (bool, bool),
    grouped: bool,
    spell_kind: bool,
) -> Result<(), Failure> {
    if spell_kind && ability.functioning_zone == FunctioningZone::Battlefield {
        return Err(unsupported(
            "compose.block",
            "battlefield trigger on a spell card",
        ));
    }
    if grouped
        && (ability.condition.intervening_if().is_some()
            || ability.programs().any(kir::reads_event_subject))
    {
        return Err(unsupported(
            "compose.block",
            "trigger:grouping:event-reference",
        ));
    }
    if action_once
        && ability
            .programs()
            .flat_map(|program| &program.instructions)
            .any(|instruction| {
                let Instruction::Kernel { node, .. } = instruction;
                node.any_node(&mut |node| matches!(node, kir::Node::IfPays { .. }))
            })
    {
        return Err(unsupported("compose.block", "trigger:action_limit:if_pays"));
    }
    let TriggerCondition::Event {
        once_each_turn,
        action_once_each_turn,
        ..
    } = &mut ability.condition
    else {
        // CR 603.8: a state trigger already can't trigger again while it
        // is pending or on the stack; a printed limit is not read.
        if once || action_once {
            return Err(unsupported("compose.block", "trigger:state:limit"));
        }
        return Ok(());
    };
    *once_each_turn = once;
    *action_once_each_turn = action_once;
    Ok(())
}

/// The kernel scope a block's control nodes are attributed under. X is
/// admitted here; definition admission decides it (CR 107.3).
fn control_env<'a>(
    context: Context,
    source_zone: FunctioningZone,
    targets: &'a [TargetSpec],
    event: Option<&'a kir::EventPattern>,
) -> kir::Env<'a> {
    kir::Env {
        // Definition admission decides it, as for X.
        in_combat: true,
        linked_costs: &[],
        linked_type: true,
        // Definition admission decides it, as for X.
        aura: true,
        context,
        source_zone,
        targets,
        event,
        announced_x: true,
        // Definition admission decides it, as for X.
        divided: true,
        single_cost_object: false,
        exiles_graveyard_source: false,
        chosen_counter_removal: false,
        granted: false,
    }
}

/// What keeps one record out of composition, for the gap report.
#[derive(Default)]
pub(super) struct Blockers {
    /// Every card-wide reference-graph failure, in the order `lower`
    /// enforces them before any block is inspected.
    pub bindings: Vec<Failure>,
    /// The first failure of every printed block that does not lower.
    pub blocks: Vec<(usize, Failure)>,
    /// A failure outside the blocks once binding checks are deferred: an
    /// integrity check before them or a card-wide step after them.
    pub card: Option<Failure>,
}

/// The sentinel a deferred composition returns once some block failed.
const BLOCKS_FAILED: &str = "blocks failed";

pub(super) fn lower(
    archive: &AcceptedArchive,
    record: &VerifiedRow,
) -> Result<Definition, Failure> {
    compose(archive, record, None)
}

/// A card-wide reference-graph check: enforced by `lower`, recorded (every
/// failure, in the enforced order) by `probe_blockers`.
fn binding_gate(
    check: Result<(), Failure>,
    deferred: &mut Option<&mut Blockers>,
) -> Result<(), Failure> {
    match (check, deferred) {
        (Err(failure), Some(found)) => {
            found.bindings.push(failure);
            Ok(())
        }
        (check, _) => check,
    }
}

fn compose(
    archive: &AcceptedArchive,
    record: &VerifiedRow,
    deferred: Option<&mut Blockers>,
) -> Result<Definition, Failure> {
    compose_card(archive, ingest::read_card(record)?, deferred)
}

/// The blocker probe's entry (`coverage/blocker_probe.rs`, its only caller):
/// the deferred blockers of a card it has already read (and possibly
/// edited), with the card-wide failure if one stopped it.
pub(crate) fn probe_blockers(archive: &AcceptedArchive, card: ingest::CardSource) -> Blockers {
    let mut found = Blockers::default();
    found.card = compose_card(archive, card, Some(&mut found))
        .err()
        .filter(|failure| !(failure.path == "compose" && failure.reason == BLOCKS_FAILED));
    found
}

fn compose_card(
    archive: &AcceptedArchive,
    mut card: ingest::CardSource,
    mut deferred: Option<&mut Blockers>,
) -> Result<Definition, Failure> {
    // The generated AST, the account and the lowering mirror all read an
    // explicit `null` as an absent term; the archive never prints one, so a
    // `null` anywhere (an object member or an array element) rejects under
    // its field's name before any decoder can drop it.
    for (source, face) in &card.faces {
        let printed: serde_json::Value = decode(face.abilities.get(), "abilities")?;
        if let Some(field) = null_field(&printed, "abilities") {
            return Err(unsupported("operand", format!("operand:ast:null:{field}")));
        }
        if !probe::skip_printed_lines() {
            printed_lines(source, face, card.verified_faces)?;
        }
    }
    // Rust accounts for every reference; a card it cannot account for is
    // rejected at the shape it declined.
    let (mut resolution, typed_faces) = block_account::account(&mut card)?;
    if resolution.face_count() != card.faces.len() || typed_faces.len() != card.faces.len() {
        return Err(invalid("resolution", "missing or duplicated resolved face"));
    }
    if typed_faces
        .iter()
        .flat_map(|(typed, _)| typed)
        .any(|ability| {
            matches!(ability, ast::Ability::Triggered(triggered)
            if matches!(*triggered.trigger, ast::Trigger::FinalChapterAbility(_)))
        })
    {
        return Err(unsupported(
            "compose.block",
            "trigger:final-chapter-ability",
        ));
    }
    // CR 702.102: the halves a fused lowering reads again.
    // CR 709.5: the halves a Room's both-unlocked lowering reads again.
    let fused_input =
        (fuse::printed(&card) || card.is_room()).then(|| (card.faces.clone(), typed_faces.clone()));
    let mut lowered = Vec::new();
    let faces = std::mem::take(&mut card.faces).into_iter().zip(typed_faces);
    for (index, (face, typed_blocks)) in faces.enumerate() {
        resolution.select_face(index)?;
        let result = compose_face(
            archive,
            &card,
            index,
            face,
            typed_blocks,
            &resolution,
            deferred.as_deref_mut(),
            None,
        );
        match result {
            Ok(face) => lowered.push(face),
            Err(failure)
                if deferred.is_some()
                    && failure.path == "compose"
                    && failure.reason == BLOCKS_FAILED => {}
            Err(failure) => return Err(failure),
        }
    }
    if deferred
        .as_ref()
        .is_some_and(|found| !found.blocks.is_empty())
    {
        return Err(unsupported("compose", BLOCKS_FAILED));
    }
    let back = if lowered.len() == 2 {
        lowered.pop()
    } else {
        None
    };
    let mut front = lowered
        .pop()
        .ok_or_else(|| invalid("faces", "no lowered face"))?;
    if let Some(mut back) = back {
        let keywords: Vec<_> = front
            .keywords
            .iter()
            .chain(&back.keywords)
            .copied()
            .collect();
        keywords::printed(
            &card.source,
            &keywords,
            !front.protection_qualities.is_empty() || !back.protection_qualities.is_empty(),
        )?;
        match card.layout {
            // CR 202.3b, 712.6d: the back face's mana value uses the front
            // face's mana cost.
            FaceLayout::Transforming => {
                back.characteristics.front_face_mana_value =
                    Some(front.characteristics.printed_mana_value());
            }
            // CR 202.2: the card's printed colors are its normal part's.
            FaceLayout::Adventurer | FaceLayout::Preparation => {
                let printed: BTreeSet<_> = card.printed_colors().into_iter().flatten().collect();
                if front.characteristics.colors.iter().collect::<BTreeSet<_>>() != printed {
                    return Err(invalid(
                        "source.colors",
                        "normal part colors disagree with its mana cost",
                    ));
                }
            }
            FaceLayout::Split => {
                let colors: BTreeSet<_> = front
                    .characteristics
                    .colors
                    .iter()
                    .chain(&back.characteristics.colors)
                    .collect();
                if colors != card.printed_colors().into_iter().flatten().collect() {
                    return Err(unsupported(
                        "source.colors",
                        "split colors disagree with the combined mana cost",
                    ));
                }
            }
            FaceLayout::Single | FaceLayout::ModalDoubleFaced => {}
        }
        front.layout = card.layout;
        front.back_face = Some(Box::new(back));
        if let Some((faces, typed)) = fused_input {
            let room = card.is_room();
            let both = continued_face(archive, &card, &mut resolution, &front, faces, typed, room)?;
            if room {
                front.room = Some(Box::new(room::states(&front, both)));
            } else {
                front.fused = Some(Box::new(fuse::finish(&front, both)));
            }
        }
        front.capabilities = front.requirements();
    } else {
        keywords::printed_with_grants(&card.source, &front)?;
    }
    front
        .validate_for_archive(archive)
        .map_err(|e| unsupported("composition", e))?;
    Ok(front)
}

/// CR 702.102b-d, 709.4c: the right half lowered again, continuing the
/// lowered left half: its program for a fused spell, its abilities for a
/// Room with both halves unlocked.
fn continued_face(
    archive: &AcceptedArchive,
    card: &CardSource,
    resolution: &mut resolution::Resolution,
    root: &Definition,
    faces: Vec<(SourceFace, ParseResult)>,
    typed: Vec<block_account::SplitBlocks>,
    room: bool,
) -> Result<Definition, Failure> {
    let back = root
        .back_face
        .as_deref()
        .ok_or_else(|| invalid("faces", "split card without its right half"))?;
    if room {
        room::admitted([root, back])?;
    } else {
        fuse::admitted(root, back)?;
    }
    let (Ok([left, right]), Ok([(left_typed, _), right_typed])) =
        (<[_; 2]>::try_from(faces), <[_; 2]>::try_from(typed))
    else {
        return Err(invalid("faces", "expected two split halves"));
    };
    let seed = fuse::Seed {
        left: root,
        lines: &left.1.lines,
        typed: &left_typed,
        room,
    };
    resolution.select_face(1)?;
    let right = compose_face(
        archive,
        card,
        1,
        right,
        right_typed,
        resolution,
        None,
        Some(&seed),
    )?;
    Ok(right)
}

/// The normalized source must be the parsed blocks' text (blocks may group
/// its lines differently), and each line must carry the same AST as the
/// aggregate; nothing may be unaccounted.
/// Checked before the account reads either.
fn printed_lines(source: &SourceFace, result: &ParseResult, verified: bool) -> Result<(), Failure> {
    let normalized = source_lines(&source.oracle_text, &source.name, &source.type_line)?;
    let parsed: Vec<String> = result
        .lines
        .iter()
        .map(|l| normalization::literal_spelling(&l.text))
        .collect();
    // The same printed lines grouped into different blocks (the parser keeps
    // a rider line such as an ability-word "instead" with the block it
    // modifies) pass on; the account decides each block's extra lines.
    if normalized != parsed && normalized.join("\n") != parsed.join("\n") {
        return Err(
            if normalization::differs_only_in_self_names(
                &normalized,
                &parsed,
                &source.name,
                &source.type_line,
            ) {
                unsupported("lines", "self name spelled differently from the parse")
            } else {
                invalid(
                    "lines",
                    "source contains unaccounted or mismatched normalized blocks",
                )
            },
        );
    }
    if verified {
        // P6 already proved the aggregate and its blocks are the same AST.
        if result.lines.iter().any(|line| line.text.is_empty()) {
            return Err(invalid("lines", "line and aggregate ability disagree"));
        }
    } else {
        let original: Vec<serde_json::Value> = decode(result.abilities.get(), "abilities")?;
        for (line, ability) in result.lines.iter().zip(&original) {
            if &line.ability != ability || line.text.is_empty() {
                return Err(invalid("lines", "line and aggregate ability disagree"));
            }
        }
    }
    Ok(())
}

fn compose_face(
    archive: &AcceptedArchive,
    card_source: &CardSource,
    part: usize,
    (source, result): (SourceFace, ParseResult),
    // The face's complete typed AST, decoded and split once by the block
    // account, and what an anchor-word split made of each block.
    (typed_blocks, anchors): block_account::SplitBlocks,
    resolution: &resolution::Resolution,
    mut deferred: Option<&mut Blockers>,
    // CR 702.102d: the lowered left half a fused lowering continues.
    seed: Option<&fuse::Seed<'_>>,
) -> Result<Definition, Failure> {
    {
        binding_gate(
            resolution.references_with_types(&typed_blocks),
            &mut deferred,
        )?;
        // Every unaccounted step is its own binding blocker; `lower`
        // rejects at the first.
        match resolution.unaccounted_steps(&typed_blocks) {
            Err(failure) => binding_gate(Err(failure), &mut deferred)?,
            Ok(steps) => {
                for (_, _, effect) in steps {
                    binding_gate(
                        Err(unsupported("resolution", format!("step:{effect}"))),
                        &mut deferred,
                    )?;
                }
            }
        }
        binding_gate(resolution.referenced(&typed_blocks), &mut deferred)?;
        binding_gate(resolution.source_exclusions(&typed_blocks), &mut deferred)?;
    }
    let types = type_line::parse(
        &source.type_line,
        card_source.layout == FaceLayout::Adventurer && part == 1,
        card_source.is_room(),
    )?;
    let kind = types.kind;
    let noun = match kind {
        CardKind::Kindred => return Err(invalid("source.type_line", "missing primary card type")),
        CardKind::Creature => "creature",
        CardKind::Planeswalker => "planeswalker",
        CardKind::Artifact => "artifact",
        CardKind::Enchantment => "enchantment",
        CardKind::Land => "land",
        CardKind::Instant | CardKind::Sorcery => "spell",
    };
    let canonical = resolution.canonical_blocks(&typed_blocks, noun)?;
    if typed_blocks.len() != result.lines.len() {
        return Err(invalid("lines", "unaccounted archived ability block"));
    }
    let block_offset = resolution.block_offset();
    let spell_kind = matches!(kind, CardKind::Instant | CardKind::Sorcery);
    let stars = [&source.power, &source.toughness].map(|stat| {
        stat.as_deref()
            .and_then(|text| assemble::printed_stat(text).ok())
            .and_then(|(_, star)| star)
    });
    let (mut definition, mut labels) =
        assemble::shell(archive, card_source, part, source, &result, types)?;
    // CR 601.2c, 702.102d: a fused right half's blocks follow the left
    // half's, in its program and its labels.
    let label_base = seed.map_or(0, fuse::Seed::blocks);
    if let Some(seed) = seed {
        seed.start(&mut definition, &mut labels)?;
    }
    let additional_types = definition.characteristics.additional_types.clone();
    let subtypes = definition.characteristics.subtypes.clone();
    let card = Card {
        kind,
        additional_types: &additional_types,
        subtypes: &subtypes,
        door: card_source.is_room().then_some(if part == 0 {
            kir::SplitHalf::Left
        } else {
            kir::SplitHalf::Right
        }),
    };
    // CR 115.3: each printed block announces its own target occurrences.
    let mut slots = BTreeMap::new();
    let mut has_mode_cost = false;
    // CR 614.12c: each anchor-word choice block's static ability index.
    let mut anchor_choices = BTreeMap::new();
    let mut class_level = None;
    let mut band: Option<class::Band> = None;
    for (block, ability) in canonical.into_iter().enumerate() {
        if let Some(symbol) = class::band(&ability) {
            if let Some(previous) = band.take() {
                previous.finish(&mut definition, &mut labels)?;
            }
            band = Some(class::Band::new(
                symbol,
                definition.clone(),
                source_block(block)?,
            ));
        }
        let gated = match &ability {
            ast::Ability::ClassLevelBar(bar) => {
                class_level = Some(class::level(bar.level)?);
                None
            }
            _ => class_level.map(|level| (level, definition.clone())),
        };
        let refs = resolution.block_refs(block)?;
        // The block is one ability: one id space for its bound variables.
        let vars = VarIds::default();
        // CR 614.12c: an anchor option may only add its triggered abilities.
        let before = matches!(anchors[block], Some(anchor_words::Anchor::Option { .. }))
            .then(|| definition.clone());
        // `lower` stops at the first failing block; `blockers` records the
        // first failure of each block and goes on to the next.
        let lowered = (|| -> Result<(), Failure> {
            let label = source_block(label_base + block)?;
            // CR 607.2a: a block that reads the face's linked exile, and the
            // one block whose exile it reads.
            let _reading = linked_exile::reading(&typed_blocks, block)?;
            let producer = linked_exile::producer(&typed_blocks, block);
            let line = &result.lines[block].text;
            resolution.spans(block, line, &typed_blocks[block])?;
            let segments = resolution.segments(block)?;
            let mut ability = ability;
            if line.contains("you may have ") || line.contains("You may have ") {
                let effects = match &mut ability {
                    ast::Ability::Chapter(ability) => Some(&mut ability.effects),
                    ast::Ability::Spell(ability) => Some(&mut ability.effects),
                    ast::Ability::Loyalty(ability) => Some(&mut ability.effects),
                    ast::Ability::Activated(ability) => Some(&mut ability.effects),
                    ast::Ability::Triggered(ability) => Some(&mut ability.effects),
                    _ => None,
                };
                if let Some(effects) = effects {
                    printed::bind_evaluated_choosers(effects, line, &segments);
                }
            }
            // CR 702.21a: ward instances lower whole from the typed AST; every
            // other keyword instance is admitted by name before a row reads it.
            if let ast::Ability::Keywords(ability) = &mut ability {
                for keyword in ability.keywords.iter_mut().filter(|k| k.keyword != "ward") {
                    keywords::admit(keyword)?;
                }
            }
            // CR 603.2c: a trigger's turn window, ordinal and grouping are
            // read apart from its event, before the account table borrows
            // the block.
            let trigger_modifiers = match &mut ability {
                ast::Ability::Triggered(ability) => Some(
                    trigger_limit(ability.limit.as_deref()).map(|once_each_turn| {
                        // CR 508.1m: even under a turn limit the declaration
                        // is one event, with no individual attacker binding.
                        let fold = once_each_turn
                            && !matches!(ability.trigger.as_ref(), ast::Trigger::Attacks(_));
                        (once_each_turn, ability.trigger.take_modifiers(fold))
                    }),
                ),
                _ => None,
            };
            // CR 608.2c: the account answers what each of this block's
            // reference nodes names while it lowers. The table borrows the
            // block's final tree, so none of its nodes moves or frees while
            // it answers.
            let _references = crate::references::install(&ability, refs);
            let installed = &ability;
            let _resolving_quotes = ResolvingQuotes::install(&QuotedSite {
                card: &card,
                resolution,
                block,
                tree: installed,
                typed: &typed_blocks[block],
                line: &result.lines[block],
                vars: &vars,
            });
            printed::numbers_printed(line, &typed_blocks[block], &segments)?;
            printed::amass_printed(line, &typed_blocks[block], &segments)?;
            let (activated, triggered) = (definition.activated.len(), definition.triggered.len());
            // A spell's printed blocks share one program; each announces its own
            // targets after the earlier blocks' (CR 601.2c).
            let spell_targets = definition.spell.as_ref().map_or(0, |p| p.targets.len());
            if matches!(ability, ast::Ability::Static(_)) {
                attachment_words(&card, &ability)?;
            }
            match &ability {
                ast::Ability::ClassLevelBar(bar) => {
                    let printed =
                        costs::PrintedCosts::outer(&result.lines[block], &typed_blocks[block])?;
                    definition
                        .activated
                        .push(class::activation(bar, printed, label)?);
                    labels.activated.push(label);
                }
                ast::Ability::Keywords(ability) => {
                    let ast::AbilityKeywords {
                        ability_word: word,
                        keywords: listed,
                    } = &**ability;
                    // Every keyword of the block in order, `None` for ward.
                    let names: Vec<Option<String>> = listed
                        .iter()
                        .map(|k| (k.keyword != "ward").then(|| k.keyword.replace('-', " ")))
                        .collect();
                    let (wards, keywords): (Vec<_>, Vec<_>) =
                        listed.iter().cloned().partition(|k| k.keyword == "ward");
                    let line = &result.lines[block];
                    let text = &line.text;
                    let rules_text = ability_word(word, text)?;
                    // CR 116.2f, 116.2h: this definition has one hand action.
                    if keywords
                        .iter()
                        .filter(|k| matches!(k.keyword.as_str(), "foretell" | "suspend"))
                        .count()
                        + usize::from(definition.hand_exile.is_some())
                        > 1
                    {
                        return Err(unsupported(
                            "keyword",
                            "keyword:multiple_hand_exile_actions",
                        ));
                    }
                    // CR 702.157b: instances need independent declaration keys.
                    if keywords
                        .iter()
                        .filter(|k| k.keyword == mtg_contracts::SQUAD_COST)
                        .count()
                        + usize::from(definition.spell.as_ref().is_some_and(|p| {
                            p.optional_additional_costs
                                .iter()
                                .any(|cost| cost.identity == mtg_contracts::SQUAD_COST)
                        }))
                        > 1
                    {
                        return Err(unsupported("keyword", "keyword:squad:multiple-instances"));
                    }
                    match keywords.as_slice() {
                        // CR 702.124a: a partner ability modifies deck
                        // construction and functions before the game
                        // begins, on any card type; "partner with" also
                        // means an enter trigger (CR 702.124j).
                        [one]
                            if keywords::deck_construction(one)
                                && wards.is_empty()
                                && word.is_none() =>
                        {
                            if one.keyword == "partner with" {
                                definition
                                    .triggered
                                    .push(keywords::partner_with(one, label)?);
                                labels.triggered.push(label);
                            }
                        }
                        // CR 702.102a: fuse is the card's fused definition
                        // (`fuse`), not an ability of either half.
                        [one] if one.keyword == "fuse" => {
                            if card_source.layout != FaceLayout::Split
                                || !wards.is_empty()
                                || word.is_some()
                                || text != "Fuse"
                            {
                                return Err(unsupported("keyword", "keyword:fuse:printed"));
                            }
                        }
                        _ if listed.iter().any(keywords::deck_construction) => {
                            return Err(unsupported(
                                "keyword",
                                "keyword:deck-construction:combined-line",
                            ));
                        }
                        [one] if matches!(one.keyword.as_str(), "entwine" | "escalate") => {
                            has_mode_cost = true;
                        }
                        [one] if one.keyword == mtg_contracts::OVERLOAD_COST => {
                            if !spell_kind || definition.alternative_cost.is_some() {
                                return Err(unsupported("keyword", "keyword:overload:source"));
                            }
                            definition.alternative_cost =
                                Some(keywords::overload(one, label, text)?);
                        }
                        [one]
                            if matches!(
                                one.keyword.as_str(),
                                mtg_contracts::SPECTACLE_COST | mtg_contracts::DISTURB_COST
                            ) =>
                        {
                            if definition.alternative_cost.is_some()
                                || (one.keyword == mtg_contracts::DISTURB_COST
                                    && (card_source.layout != FaceLayout::Transforming
                                        || part != 0))
                            {
                                return Err(unsupported(
                                    "keyword",
                                    format!("keyword:{}:source", one.keyword),
                                ));
                            }
                            definition.alternative_cost =
                                Some(keywords::alternative_mana(one, label, text)?);
                        }
                        // CR 702.114a and 604.3: devoid applies in every zone.
                        // The frozen colors include the CDA. Preserve the mana
                        // symbols and color identity independently (CR 903.4).
                        [one] if one.keyword == "devoid" => {
                            if !wards.is_empty() {
                                return Err(unsupported("keyword", "keyword:devoid:combined-line"));
                            }
                            if !definition.characteristics.colors.is_empty() {
                                return Err(unsupported("keyword", "keyword:devoid:source-colors"));
                            }
                        }
                        // CR 702.21a: each ward instance is its own
                        // triggered ability beside the listed keywords.
                        _ if !wards.is_empty() => {
                            if word.is_some() || keywords.iter().any(keywords::is_triggered) {
                                return Err(unsupported("keyword", "keyword:ward:printed"));
                            }
                            if !keywords.is_empty() {
                                keywords::lower(&mut definition, &keywords, None)?;
                            }
                            for payment in keywords::ward_printed(&names, &wards, line)? {
                                definition.triggered.push(keywords::ward(
                                    keywords::Holder::of(&card),
                                    payment,
                                    label,
                                )?);
                                labels.triggered.push(label);
                            }
                        }
                        [one]
                            if matches!(
                                one.keyword.as_str(),
                                "delve" | "convoke" | "improvise"
                            ) =>
                        {
                            let expected = match one.keyword.as_str() {
                                "delve" => "Delve",
                                "convoke" => "Convoke",
                                _ => "Improvise",
                            };
                            if text != expected
                                || one.cost.is_some()
                                || one.filter.is_some()
                                || one.from.is_some()
                                || one.amount.is_some()
                            {
                                return Err(unsupported(
                                    "keyword",
                                    format!("keyword:{}:parameters", one.keyword),
                                ));
                            }
                            match expected {
                                "Delve" => definition.delve = true,
                                "Convoke" => definition.convoke = true,
                                _ => definition.improvise = true,
                            }
                        }
                        [one] if one.keyword == "affinity" => {
                            definition
                                .static_abilities
                                .push(keywords::affinity(one, text)?);
                            labels.statics.push(label);
                        }
                        [one] if one.keyword == "split second" => {
                            if definition.spell.is_none() || text != "Split second" {
                                return Err(unsupported("keyword", "keyword:split-second:printed"));
                            }
                            definition.static_abilities.push(StaticAbility {
                                functioning_zone: FunctioningZone::Stack,
                                effect: kir::StaticEffect::Rule {
                                    rule: kir::StaticRule::RestrictStackActions,
                                    condition: None,
                                },
                            });
                            labels.statics.push(label);
                        }
                        listed
                            if !listed.is_empty()
                                && listed.iter().all(|keyword| keyword.keyword == "undaunted") =>
                        {
                            for _ in listed {
                                definition.static_abilities.push(keywords::undaunted());
                                labels.statics.push(label);
                            }
                        }
                        [one] if one.keyword == "crew" => {
                            if card.kind != CardKind::Artifact || card.subtypes != ["Vehicle"] {
                                return Err(unsupported("keyword", "keyword:crew:parameters"));
                            }
                            definition.activated.push(keywords::crew(one, label, text)?);
                            labels.activated.push(label);
                        }
                        [one] if one.keyword == "equip" => {
                            definition
                                .activated
                                .push(keywords::equip(one, label, rules_text, line)?);
                            labels.activated.push(label);
                        }
                        [one]
                            if matches!(
                                one.keyword.as_str(),
                                "living weapon" | "for mirrodin!" | "job select"
                            ) =>
                        {
                            definition.triggered.push(keywords::token_equipment(
                                &card,
                                one,
                                label,
                                text,
                                &card_source.source,
                            )?);
                            labels.triggered.push(label);
                        }
                        [one] if matches!(one.keyword.as_str(), "outlast" | "level up") => {
                            definition.activated.push(keywords::counter_activation(
                                keywords::Holder::of(&card),
                                one,
                                label,
                                text,
                            )?);
                            labels.activated.push(label);
                        }
                        [one] if one.keyword == "cycling" => {
                            definition
                                .activated
                                .push(keywords::cycling(one, label, text)?);
                            labels.activated.push(label);
                        }
                        [one] if one.keyword == "ninjutsu" => {
                            definition
                                .activated
                                .push(keywords::ninjutsu(one, label, text)?);
                            labels.activated.push(label);
                        }
                        [one] if one.keyword == "typecycling" => {
                            definition
                                .activated
                                .push(keywords::typecycling(one, label, text)?);
                            labels.activated.push(label);
                        }
                        [one]
                            if matches!(
                                one.keyword.as_str(),
                                "kicker" | "multikicker" | "squad"
                            ) =>
                        {
                            let declaration = keywords::linked_cost(one, label, line)?;
                            let squad = declaration.identity == mtg_contracts::SQUAD_COST;
                            let spell = definition
                                .spell
                                .as_mut()
                                .filter(|s| {
                                    !(squad && spell_kind
                                        || s.optional_additional_costs
                                            .iter()
                                            .any(|c| c.identity == declaration.identity))
                                })
                                .ok_or_else(|| {
                                    unsupported(
                                        "keyword",
                                        format!("keyword:{}:source", declaration.identity),
                                    )
                                })?;
                            spell.optional_additional_costs.push(declaration);
                            if squad {
                                definition.triggered.push(keywords::squad(label));
                                labels.triggered.push(label);
                            }
                        }
                        // CR 702.27a: buyback uses the same announcement as kicker.
                        [one] if one.keyword == mtg_contracts::BUYBACK_COST => {
                            let spell = definition
                                .spell
                                .as_mut()
                                .filter(|s| {
                                    spell_kind
                                        && !s
                                            .optional_additional_costs
                                            .iter()
                                            .any(|c| c.identity == mtg_contracts::BUYBACK_COST)
                                })
                                .ok_or_else(|| unsupported("keyword", "keyword:buyback:source"))?;
                            spell
                                .optional_additional_costs
                                .push(keywords::buyback(one, label, line)?);
                        }
                        // CR 702.74a: evoke is an alternative cost of a
                        // permanent spell plus the entering sacrifice trigger.
                        [one] if one.keyword == mtg_contracts::EVOKE_COST => {
                            if spell_kind
                                || definition.spell.is_none()
                                || definition.alternative_cost.is_some()
                            {
                                return Err(unsupported("keyword", "keyword:evoke:source"));
                            }
                            definition.alternative_cost = Some(keywords::evoke(one, label, line)?);
                            definition
                                .triggered
                                .push(TriggeredAbility::evoke_sacrifice(label));
                            labels.triggered.push(label);
                        }
                        // CR 702.109a: dash is an alternative cost of a
                        // creature spell with a captured end-step return.
                        [one] if one.keyword == mtg_contracts::DASH_COST => {
                            if spell_kind
                                || definition.spell.is_none()
                                || definition.alternative_cost.is_some()
                                || definition.characteristics.kind != CardKind::Creature
                            {
                                return Err(unsupported("keyword", "keyword:dash:source"));
                            }
                            definition.alternative_cost = Some(keywords::dash(one, label, text)?);
                        }
                        [one] if one.keyword == "encore" => {
                            if card.kind != CardKind::Creature || word.is_some() {
                                return Err(unsupported("keyword", "keyword:encore:source"));
                            }
                            definition
                                .activated
                                .push(keywords::encore(one, label, text)?);
                            labels.activated.push(label);
                        }
                        // CR 702.128a, 702.129a: a creature card's graveyard
                        // token copy with the keyword's exceptions.
                        [one] if let Some(copy) = keywords::graveyard_copy_kind(&one.keyword) => {
                            if card.kind != CardKind::Creature || word.is_some() {
                                let name = one.keyword.as_str();
                                return Err(unsupported(
                                    "keyword",
                                    format!("keyword:{name}:source"),
                                ));
                            }
                            definition
                                .activated
                                .push(keywords::graveyard_copy(one, copy, label, text)?);
                            labels.activated.push(label);
                        }
                        // CR 702.84a: unearth is a graveyard ability of a
                        // permanent card.
                        [one] if one.keyword == "unearth" => {
                            if spell_kind || definition.spell.is_none() {
                                return Err(unsupported("keyword", "keyword:unearth:source"));
                            }
                            definition
                                .activated
                                .push(keywords::unearth(one, label, line)?);
                            labels.activated.push(label);
                        }
                        // CR 702.30a: echo is a triggered ability of a permanent.
                        [one] if one.keyword == "echo" => {
                            if spell_kind || definition.spell.is_none() {
                                return Err(unsupported("keyword", "keyword:echo:source"));
                            }
                            definition.triggered.push(keywords::echo(one, label, text)?);
                            labels.triggered.push(label);
                        }
                        // CR 702.138a: escape casts the card from its owner's
                        // graveyard for an alternative cost.
                        [one] if one.keyword == "escape" => {
                            if definition.spell.is_none() || definition.can_cast_from_graveyard() {
                                return Err(unsupported("keyword", "keyword:escape:source"));
                            }
                            definition.escape = Some(keywords::escape(one, text)?);
                        }
                        // CR 702.88a, c: rebound exiles an instant or sorcery
                        // cast from hand as it resolves and casts it free at
                        // its controller's next upkeep; instances are redundant.
                        [one] if one.keyword == "rebound" => {
                            if !spell_kind || text != "Rebound" {
                                return Err(unsupported("keyword", "keyword:rebound:source"));
                            }
                            definition
                                .rebound
                                .get_or_insert_with(|| kir::Node::rebound(label));
                        }
                        // CR 702.35a, 702.94a: madness and miracle are a
                        // hand static and the trigger linked to it.
                        [one] if matches!(one.keyword.as_str(), "madness" | "miracle") => {
                            let name = one.keyword.as_str();
                            let ability = u32::try_from(definition.static_abilities.len());
                            let (Some(_), Ok(ability)) = (&definition.spell, ability) else {
                                return Err(unsupported(
                                    "keyword",
                                    format!("keyword:{name}:source"),
                                ));
                            };
                            let (rule, trigger) = if name == "madness" {
                                let mana = keywords::madness(one, text)?;
                                (
                                    StaticAbility::madness(),
                                    TriggeredAbility::madness(ability, mana, label),
                                )
                            } else {
                                let mana = keywords::miracle(one, text)?;
                                (
                                    StaticAbility::miracle(),
                                    TriggeredAbility::miracle(ability, mana, label),
                                )
                            };
                            definition.static_abilities.push(rule);
                            labels.statics.push(label);
                            definition.triggered.push(trigger);
                            labels.triggered.push(label);
                        }
                        // CR 702.89a: umbra armor appears on Auras.
                        [one] if one.keyword == "umbra armor" => {
                            let aura = definition
                                .characteristics
                                .subtypes
                                .iter()
                                .any(|subtype| subtype == "Aura");
                            if !aura || text != "Umbra armor" {
                                return Err(unsupported("keyword", "keyword:umbra armor:source"));
                            }
                            definition
                                .static_abilities
                                .push(StaticAbility::umbra_armor());
                            labels.statics.push(label);
                        }
                        // CR 702.127a: only the half bearing the keyword.
                        [one] if one.keyword == "aftermath" => {
                            if card_source.layout != FaceLayout::Split
                                || !spell_kind
                                || definition.can_cast_from_graveyard()
                                || text != "Aftermath"
                            {
                                return Err(unsupported("keyword", "keyword:aftermath:source"));
                            }
                            definition.aftermath = true;
                        }
                        // CR 702.81a: retrace lets an instant or sorcery be
                        // cast from its owner's graveyard for a land discard.
                        [one] if one.keyword == "retrace" => {
                            if !spell_kind || definition.can_cast_from_graveyard() {
                                return Err(unsupported("keyword", "keyword:retrace:source"));
                            }
                            definition.retrace = true;
                        }
                        // CR 702.133a: discard a card as an additional cost
                        // on the graveyard route; exile it on stack departure.
                        [one] if one.keyword == "jump-start" => {
                            if !spell_kind
                                || definition.can_cast_from_graveyard()
                                || text != "Jump-start"
                            {
                                return Err(unsupported("keyword", "keyword:jump-start:source"));
                            }
                            definition.graveyard_costs.push(CostTerm::Object {
                                cost: ObjectCost::Chosen(ChosenObjectCost {
                                    action: ChosenCostAction::Discard,
                                    filter: Pred::default(),
                                    count: CostQuantity::fixed(1),
                                    minimum_power: None,
                                    another: false,
                                }),
                            });
                        }
                        // CR 702.34a: flashback is an instant's or sorcery's
                        // alternative cost from its owner's graveyard.
                        [one] if one.keyword == "flashback" => {
                            if !spell_kind || definition.can_cast_from_graveyard() {
                                return Err(unsupported("keyword", "keyword:flashback:source"));
                            }
                            let (mana, payment) = keywords::flashback(one, line)?;
                            definition.flashback = Some(mana);
                            definition.graveyard_costs.extend(payment);
                        }
                        // CR 702.143a: foretell exiles this card from its
                        // owner's hand as a special action, to be cast later.
                        [one] if one.keyword == "foretell" => {
                            if definition.spell.is_none() {
                                return Err(unsupported("keyword", "keyword:foretell:source"));
                            }
                            definition.hand_exile = Some(keywords::foretell(one, text)?);
                        }
                        // CR 702.62a: suspend exiles this card from its
                        // owner's hand; its triggers function in exile.
                        [one] if one.keyword == "suspend" => {
                            if definition.spell.is_none() {
                                return Err(unsupported("keyword", "keyword:suspend:source"));
                            }
                            let (action, triggers) = keywords::suspend(one, label, text)?;
                            definition.hand_exile = Some(action);
                            definition.triggered.extend(triggers);
                            labels.triggered.extend([label, label]);
                            definition.keywords.push(KeywordAbility::Suspend);
                        }
                        // CR 702.37a-b: morph and megamorph let this
                        // permanent card be cast face down (CR 708.2a).
                        [one] if matches!(one.keyword.as_str(), "morph" | "megamorph") => {
                            if spell_kind || definition.face_down.is_some() {
                                return Err(unsupported("keyword", "keyword:morph:source"));
                            }
                            definition.face_down = Some(keywords::face_down(one, text)?);
                        }
                        [one] if one.keyword == "enchant" => {
                            let spell = definition
                                .spell
                                .as_mut()
                                .filter(|s| {
                                    s.targets.is_empty()
                                        && definition.characteristics.has_supported_aura_subtypes()
                                })
                                .ok_or_else(|| unsupported("keyword", "keyword:enchant:source"))?;
                            spell.targets.push(keywords::enchant(one, text)?);
                        }
                        // CR 702.73a: changeling is a characteristic-defining
                        // ability, "This object is every creature type"; it
                        // functions in every zone (CR 604.3).
                        _ if keywords.iter().any(|k| k.keyword == "changeling") => {
                            let (changeling, rest): (Vec<_>, Vec<_>) = keywords
                                .iter()
                                .cloned()
                                .partition(|k| k.keyword == "changeling");
                            if changeling.len() != 1
                                || !keywords::bare(&changeling[0])
                                || !definition.characteristics.can_have_creature_types()
                            {
                                return Err(unsupported("keyword", "keyword:changeling:source"));
                            }
                            definition.characteristics.all_creature_types = true;
                            if !rest.is_empty() {
                                keywords::lower(&mut definition, &rest, Some(text))?;
                            }
                        }
                        // CR 702.108a, 702.45a, 702.135a, 702.46a:
                        // a triggered keyword is the trigger its rule
                        // defines; each printed instance is its own ability.
                        _ if keywords.iter().any(keywords::is_triggered) => {
                            let (triggers, rest): (Vec<_>, Vec<_>) =
                                keywords.iter().cloned().partition(keywords::is_triggered);
                            if !rest.is_empty() {
                                keywords::lower(&mut definition, &rest, None)?;
                            }
                            keywords::triggered_printed(&keywords, text, &card_source.source)?;
                            for keyword in &triggers {
                                definition.triggered.push(keywords::triggered(
                                    keywords::Holder::of(&card),
                                    keyword,
                                    label,
                                )?);
                                labels.triggered.push(label);
                                if let Some(ability) = keywords::triggered_static(keyword) {
                                    definition.static_abilities.push(ability);
                                    labels.statics.push(label);
                                }
                                // CR 702.25a, 702.147a: filters also read the marker.
                                let marker = match keyword.keyword.as_str() {
                                    "flanking" => KeywordAbility::Flanking,
                                    "decayed" => KeywordAbility::Decayed,
                                    _ => continue,
                                };
                                if !definition.keywords.contains(&marker) {
                                    definition.keywords.push(marker);
                                }
                            }
                        }
                        _ => keywords::lower(&mut definition, &keywords, Some(text))?,
                    }
                }
                ast::Ability::Static(ability) => {
                    let ast::AbilityStatic {
                        ability_word: word,
                        effect,
                    } = &**ability;
                    ability_word(word, &result.lines[block].text)?;
                    if matches!(&**effect, ast::StaticEffect::LevelBand(b) if b.abilities.is_empty())
                    {
                        // The gate consumes this symbol and its P/T box with the body.
                        return Ok(());
                    }
                    if let Some(cda) = rules::characteristic_pt(effect) {
                        definition.static_abilities.push(cda?);
                        labels.statics.push(label);
                        return Ok(());
                    } else if let Some(cda) = rules::every_creature_type_cda(effect) {
                        cda?;
                        if !definition.characteristics.can_have_creature_types() {
                            return Err(unsupported("static", "static:cda-types:noncreature"));
                        }
                        definition.characteristics.all_creature_types = true;
                        return Ok(());
                    } else if let Some(cost) = printed_alternative::lower(effect, label) {
                        // CR 118.9a: one alternative cost per card.
                        if definition.alternative_cost.is_some() {
                            return Err(unsupported("static", "static:alternative-cost:second"));
                        }
                        definition.alternative_cost = Some(cost?);
                    } else if let ast::StaticEffect::BeginOnBattlefield(action) = &**effect {
                        definition.opening_hand_action =
                            Some(opening_hand::begin(action, &definition)?);
                    } else if let ast::StaticEffect::Reveal(reveal) = &**effect {
                        definition.opening_hand_action =
                            Some(opening_hand::reveal(reveal, label, &definition)?);
                    } else {
                        let site = QuotedSite {
                            card: &card,
                            resolution,
                            block,
                            tree: installed,
                            typed: &typed_blocks[block],
                            line: &result.lines[block],
                            vars: &vars,
                        };
                        let quoted = |ability: &ast::Ability| quoted_ability(ability, &site);
                        let keyword = |grant: &ast::GainedAbility, affects: &kir::Scope| {
                            granted_keyword(grant, affects, label, &site)
                        };
                        // CR 603.2d: the cause is a trigger event, lowered as one.
                        let cause = |trigger: &ast::Trigger| match events::pattern(&card, trigger)?
                        {
                            (event, None) => Ok(event),
                            (_, Some(_)) => Err(unsupported(
                                "static",
                                "static:additional-triggers:gated-cause",
                            )),
                        };
                        let abilities = lower_static(
                            effect,
                            &StaticSite {
                                quoted: &quoted,
                                keyword: &keyword,
                                block: label,
                                cause: &cause,
                            },
                        )?;
                        labels.statics.extend(abilities.iter().map(|_| label));
                        definition.static_abilities.extend(abilities);
                    }
                }
                ast::Ability::Spell(ability) if spell_kind => {
                    let ast::AbilitySpell {
                        ability_word: word,
                        effects,
                        variable_constraints,
                        cleaved,
                    } = &**ability;
                    check_block_fields(&[
                        ("variableConstraints", variable_constraints.is_some()),
                        ("cleaved", cleaved.is_some()),
                    ])?;
                    ability_word(word, &result.lines[block].text)?;
                    slots.clear();
                    let optional_placement = definition.spell.as_ref().and_then(|program| {
                        let [cost] = program.optional_additional_costs.as_slice() else {
                            return None;
                        };
                        cost.terms
                            .iter()
                            .any(|term| term.chosen_counter_placement().is_some())
                            .then(|| cost.identity.clone())
                    });
                    let site = control::Site {
                        resolution,
                        index: block,
                        typed: &typed_blocks[block],
                        context: Context::Spell,
                        optional_placement: optional_placement.as_deref(),
                        vars: &vars,
                        trigger: None,
                    };
                    if modal::declared(effects) {
                        if definition.modal_spell.is_some() {
                            return Err(unsupported(
                                "compose.effects",
                                "multiple modal declarations",
                            ));
                        }
                        let program = definition.spell.as_ref().expect("spell program");
                        definition.modal_spell = Some(modal::lower(
                            effects,
                            program.timing,
                            &result.lines[block],
                            &site,
                            keywords::mode_cost(&typed_blocks, &result.lines)?,
                        )?);
                        return printed::choices_printed(
                            &result.lines[block].text,
                            &typed_blocks[block],
                            &segments,
                            &result.lines[block].node_starts,
                        );
                    }
                    let program = definition.spell.as_mut().expect("spell program");
                    let peeled = control::peel(effects)?;
                    let refs = resolution.block_refs(block)?;
                    let counted = control::counted_operand(refs)?;
                    let binding = counted.map(|path| vars.bind_named(path));
                    let base = lower_controlled(
                        program,
                        &mut slots,
                        &peeled,
                        &site,
                        |program, slots, sentences| {
                            append_effects(
                                program,
                                sentences,
                                label_base + block,
                                slots,
                                Context::Spell,
                                Scope::default(),
                                &vars,
                            )
                        },
                    )?;
                    if let Some((path, binding)) = counted.zip(binding) {
                        if !peeled.is_plain() {
                            return Err(unsupported("compose.control", "conditional_count"));
                        }
                        control::bind_counted(&mut program.instructions, base, path, binding.id())?;
                    }
                    let base = control::join_capture(refs, &mut program.instructions, base)?;
                    control::admitted(
                        &peeled,
                        &program.instructions[base..],
                        &control_env(
                            Context::Spell,
                            FunctioningZone::Stack,
                            &program.targets,
                            None,
                        ),
                    )?;
                }
                ast::Ability::Loyalty(ability) => {
                    let ast::AbilityLoyalty {
                        cost,
                        effects,
                        restriction,
                        cost_modifications,
                        permission,
                    } = &**ability;
                    check_block_fields(&[
                        ("restriction", restriction.is_some()),
                        ("costModifications", cost_modifications.is_some()),
                        ("permission", permission.is_some()),
                    ])?;
                    // CR 606.4: fixed printed loyalty change is the sole cost.
                    // CR 107.3a: a [-X] cost announces X on activation, which
                    // the loyalty payment does not read.
                    let text = &result.lines[block].text;
                    let ast::AbilityLoyaltyCost { sign, amount } = &**cost;
                    let ast::AbilityLoyaltyCostAmount::Number(amount) = **amount else {
                        return Err(unsupported("compose.cost", "loyalty cost with X"));
                    };
                    let sign = match **sign {
                        ast::AbilityLoyaltyCostSign::N1 => 1,
                        ast::AbilityLoyaltyCostSign::Minus1 => -1,
                        ast::AbilityLoyaltyCostSign::N0 => 0,
                    };
                    let printed_cost = match (sign, amount) {
                        (1, amount) if amount > 0 => format!("+{amount}"),
                        (-1, amount) if amount > 0 => format!("-{amount}"),
                        (0, 0) => "0".to_owned(),
                        _ => return Err(unsupported("compose.cost", "unsupported loyalty cost")),
                    };
                    if kind != CardKind::Planeswalker
                        || text.split_once(": ").map(|(cost, _)| cost)
                            != Some(printed_cost.as_str())
                    {
                        return Err(unsupported(
                            "compose.cost",
                            "printed loyalty cost differs from the AST",
                        ));
                    }
                    let peeled = control::peel(effects)?;
                    let lower = |sentences: &[ast::Sentence]| -> Result<SpellProgram, Failure> {
                        direct_sentences(sentences)?;
                        let mut program = SpellProgram::instructions(SpellTiming::MainPhase);
                        append_effects(
                            &mut program,
                            sentences,
                            block,
                            &mut BTreeMap::new(),
                            Context::Activated,
                            Scope::default(),
                            &vars,
                        )?;
                        Ok(program)
                    };
                    let mut program = lower(&peeled.sentences)?;
                    let site = control::Site {
                        resolution,
                        index: block,
                        typed: &typed_blocks[block],
                        context: Context::Activated,
                        optional_placement: None,
                        vars: &vars,
                        trigger: None,
                    };
                    let instructions = (&mut program.instructions, &program.targets[..]);
                    control::apply(&peeled, &site, instructions, 0, |prefix| {
                        Ok(lower(prefix)?.instructions)
                    })?;
                    control::admitted(
                        &peeled,
                        &program.instructions,
                        &control_env(
                            Context::Activated,
                            FunctioningZone::Battlefield,
                            &program.targets,
                            None,
                        ),
                    )?;
                    definition.activated.push(ActivatedAbility {
                        keyword: None,
                        name: None,
                        x_mana: 0,
                        hybrid_mana: vec![],
                        modal: None,
                        cost_changes: vec![],
                        functioning_zone: FunctioningZone::Battlefield,
                        restriction: None,
                        cost: ActivationCost(vec![CostTerm::Loyalty {
                            change: Quantity::from(sign * amount),
                        }]),
                        program,
                    });
                    labels.activated.push(label);
                }
                ast::Ability::Activated(ability) => {
                    let immediate = is_mana_activation(&typed_blocks[block])?;
                    let printed_costs =
                        costs::PrintedCosts::outer(&result.lines[block], &typed_blocks[block])?;
                    let ast::AbilityActivated {
                        ability_word: word,
                        restriction,
                        costs,
                        effects,
                        cost_modifications,
                        variable_constraints,
                        variable_definitions,
                        payment_restriction,
                        keyword,
                        permission,
                    } = &**ability;
                    check_block_fields(&[
                        ("variableConstraints", variable_constraints.is_some()),
                        ("variableDefinitions", variable_definitions.is_some()),
                        ("paymentRestriction", payment_restriction.is_some()),
                        ("keyword", keyword.is_some()),
                        ("permission", permission.is_some()),
                    ])?;
                    ability_word(word, &result.lines[block].text)?;
                    let cost_changes = cost_modifications
                        .iter()
                        .flatten()
                        .map(activation_cost_change)
                        .collect::<Result<Vec<_>, _>>()?;
                    let (timing, restriction) =
                        activation_restrictions::lower(restriction.as_deref(), &|path| {
                            resolution.control_player(
                                block,
                                &typed_blocks[block],
                                path,
                                Context::Activated,
                            )
                        })?;
                    let mana_restriction = restriction
                        .as_ref()
                        .filter(|r| r.once_each_turn && r.window.is_none())
                        .map(|_| ManaActivationRestriction::OnceEachTurn);
                    // CR 602.2b, 700.2: the stack routes choose modes as
                    // the ability is activated.
                    if modal::declared(effects) {
                        if !cost_changes.is_empty() {
                            return Err(unsupported(
                                "compose.block",
                                "modal activation cost change",
                            ));
                        }
                        let line = &result.lines[block];
                        let site = control::Site {
                            resolution,
                            index: block,
                            typed: &typed_blocks[block],
                            context: Context::Activated,
                            optional_placement: None,
                            vars: &vars,
                            trigger: None,
                        };
                        let (mut ability, modal) = modal::lower_ability(
                            effects,
                            line,
                            modal::Header::Activated,
                            &site,
                            |sentences| {
                                direct_sentences(sentences)?;
                                activation(costs, sentences, timing, block, printed_costs, &vars)
                            },
                            |a: &mut ActivatedAbility| &mut a.program,
                        )?;
                        if spell_kind {
                            return Err(unsupported(
                                "compose.block",
                                "battlefield activation on a spell card",
                            ));
                        }
                        ability.restriction = restriction;
                        ability.name = shown_name(word, ability.functioning_zone);
                        ability.modal = Some(modal);
                        labels.activated.push(label);
                        definition.activated.push(ability);
                        return printed::choices_printed(
                            &line.text,
                            &typed_blocks[block],
                            &segments,
                            &result.lines[block].node_starts,
                        );
                    }
                    if immediate
                        && let Some(mana) =
                            conditional_mana::lower(effects, costs, block, &|path| {
                                resolution.control_player(
                                    block,
                                    &typed_blocks[block],
                                    path,
                                    Context::Activated,
                                )
                            })?
                    {
                        if spell_kind
                            || restriction.is_some()
                            || !cost_changes.is_empty()
                            || kir::mana_ability_tiers(&mana).is_err()
                        {
                            return Err(conditional_mana::reject());
                        }
                        labels.mana.push(label);
                        definition.mana_abilities.push(mana);
                        return Ok(());
                    }
                    let peeled = control::peel(effects)?;
                    // CR 605.1a, 605.3b: mana abilities use the complete
                    // typed cost, production and restriction, without
                    // resolution-time control.
                    let mana = if immediate {
                        if !peeled.is_plain() {
                            return Err(unsupported("mana.activation", "unsupported mana control"));
                        }
                        Some(
                            lower_mana_ability(
                                costs,
                                &peeled.sentences,
                                mana_restriction,
                                block,
                                Some(definition.triggered.len() as u32),
                            )?
                            .ok_or_else(|| {
                                unsupported("mana.activation", "unproved mana production")
                            })?,
                        )
                    } else {
                        None
                    };
                    if let Some(mut mana) = mana {
                        if !cost_changes.is_empty() {
                            return Err(unsupported("compose.block", "mana ability cost change"));
                        }
                        if mana.costs.chosen().is_some() {
                            costs::printed(costs, printed_costs)?;
                        }
                        if spell_kind
                            || timing != SpellTiming::Instant
                            || restriction
                                .as_ref()
                                .is_some_and(|r| r.window.is_some() || r.times_each_turn.is_some())
                        {
                            return Err(unsupported(
                                "restriction",
                                "timing restriction on a mana ability",
                            ));
                        }
                        // CR 602.5, 605.3a: "Activate only if" gates the
                        // mana ability as its activation begins.
                        mana.condition = restriction.and_then(|r| r.condition);
                        // CR 603.7a: the rider's delayed trigger is carried
                        // on the face at the index the spend rule names.
                        if let Some(rider) = spend_trigger_rider(&peeled.sentences) {
                            let trigger = crate::rules::lower_spend_trigger(rider, block)?;
                            labels.triggered.push(label);
                            definition.triggered.push(trigger);
                        }
                        labels.mana.push(label);
                        definition.mana_abilities.push(mana);
                    } else {
                        let lower = |sentences: &[ast::Sentence]| {
                            activation(costs, sentences, timing, block, printed_costs, &vars)
                        };
                        let mut ability = lower(&peeled.sentences)?;
                        if spell_kind && ability.functioning_zone == FunctioningZone::Battlefield {
                            return Err(unsupported(
                                "compose.block",
                                "battlefield activation on a spell card",
                            ));
                        }
                        ability.restriction = restriction;
                        ability.name = shown_name(word, ability.functioning_zone);
                        ability.cost_changes = cost_changes;
                        let site = control::Site {
                            resolution,
                            index: block,
                            typed: &typed_blocks[block],
                            context: Context::Activated,
                            optional_placement: None,
                            vars: &vars,
                            trigger: None,
                        };
                        control::apply(
                            &peeled,
                            &site,
                            (&mut ability.program.instructions, &ability.program.targets),
                            0,
                            |prefix| Ok(lower(prefix)?.program.instructions),
                        )?;
                        control::admitted(
                            &peeled,
                            &ability.program.instructions,
                            &control_env(
                                Context::Activated,
                                ability.functioning_zone,
                                &ability.program.targets,
                                None,
                            ),
                        )?;
                        if producer {
                            linked_exile::mark_producer(&mut ability.program.instructions)?;
                        }
                        labels.activated.push(label);
                        definition.activated.push(ability);
                    }
                }
                ast::Ability::AdditionalCost(ability) => {
                    let ast::AbilityAdditionalCost {
                        ability_word: word,
                        costs,
                        optional,
                        cost_modifications,
                        variable_constraints,
                    } = &**ability;
                    ability_word(word, &result.lines[block].text)?;
                    for (field, present) in [
                        ("cost-modifications", cost_modifications.is_some()),
                        ("variable-constraints", variable_constraints.is_some()),
                    ] {
                        if present {
                            return Err(unsupported(
                                "additional-cost",
                                format!("kind:additional-cost:{field}"),
                            ));
                        }
                    }
                    let spell = definition
                        .spell
                        .as_mut()
                        .ok_or_else(|| unsupported("additional-cost", "source"))?;
                    if optional.is_some() {
                        costs::optional_additional(costs, &result.lines[block].text, block, spell)?;
                    } else {
                        costs::spell_additional(costs, &result.lines[block].text, spell)?;
                    }
                }
                ast::Ability::Chapter(ability) => {
                    let ast::AbilityChapter {
                        chapters,
                        ability_word,
                        effects,
                    } = &**ability;
                    let site = control::Site {
                        resolution,
                        index: block,
                        typed: &typed_blocks[block],
                        context: Context::Triggered,
                        optional_placement: None,
                        vars: &vars,
                        trigger: None,
                    };
                    let abilities = sagas::chapters(
                        &card,
                        chapters.clone(),
                        ability_word,
                        effects,
                        &result.lines[block].text,
                        &site,
                    )?;
                    labels
                        .triggered
                        .extend(std::iter::repeat_n(label, abilities.len()));
                    definition.triggered.extend(abilities);
                }
                ast::Ability::Triggered(ability) => {
                    let ast::AbilityTriggered {
                        ability_word: word,
                        condition,
                        trigger: event,
                        effects,
                        limit: _,
                        variable_constraints,
                        action_limit,
                    } = &**ability;
                    check_block_fields(&[("variableConstraints", variable_constraints.is_some())])?;
                    // CR 603.2h: the AST admits only "Do this only once each
                    // turn" (maximum 1, period turn).
                    let action_once = action_limit.is_some();
                    let (once_each_turn, modifiers) = trigger_modifiers
                        .ok_or_else(|| invalid("compose.block", "trigger modifiers"))??;
                    ability_word(word, &result.lines[block].text)?;
                    printed::intervening_if(
                        &result.lines[block].text,
                        &typed_blocks[block],
                        &segments,
                    )?;
                    let condition = condition.as_deref().map(|clause| (clause, refs));
                    let site = control::Site {
                        resolution,
                        index: block,
                        typed: &typed_blocks[block],
                        context: Context::Triggered,
                        optional_placement: None,
                        vars: &vars,
                        trigger: None,
                    };
                    let modal = modal::declared(effects);
                    let limited = once_each_turn || action_once || modifiers.occurrence.is_some();
                    for zone in trigger_zones(&card, event, limited)? {
                        let event = (&**event, zone);
                        let lower = |sentences: &[ast::Sentence]| {
                            trigger(&card, event, &modifiers, sentences, condition, block, &vars)
                        };
                        // CR 603.3c, 700.2: modes are chosen as the trigger is
                        // put on the stack.
                        let mut ability = if modal {
                            let (mut ability, modal) = modal::lower_ability(
                                effects,
                                &result.lines[block],
                                modal::Header::Triggered,
                                &site,
                                |sentences| {
                                    direct_sentences(sentences)?;
                                    lower(sentences)
                                },
                                |a: &mut TriggeredAbility| &mut a.program,
                            )?;
                            ability.modal = Some(modal);
                            ability
                        } else {
                            // Read the original payment and body before peeling
                            // control.
                            let peeled = control::peel(effects)?;
                            let mut ability = lower(&peeled.sentences)?;
                            // CR 603.2, 608.2c: a resolving "if" may read the
                            // source this lowered event proves.
                            let site = control::Site {
                                trigger: Some(control::Trigger {
                                    roles: ability
                                        .condition
                                        .event()
                                        .map(crate::operands::EventRoles::of)
                                        .unwrap_or_default(),
                                    zone: ability.functioning_zone,
                                }),
                                ..site
                            };
                            control::apply(
                                &peeled,
                                &site,
                                (&mut ability.program.instructions, &ability.program.targets),
                                0,
                                |prefix| Ok(lower(prefix)?.program.instructions),
                            )?;
                            control::admitted(
                                &peeled,
                                &ability.program.instructions,
                                &control_env(
                                    Context::Triggered,
                                    ability.functioning_zone,
                                    &ability.program.targets,
                                    ability.condition.event(),
                                ),
                            )?;
                            if producer {
                                linked_exile::mark_producer(&mut ability.program.instructions)?;
                            }
                            ability
                        };
                        finish_printed_trigger(
                            &mut ability,
                            (once_each_turn, action_once),
                            modifiers.grouped,
                            spell_kind,
                        )?;
                        labels.triggered.push(label);
                        definition.triggered.push(ability);
                    }
                    if modal {
                        return printed::choices_printed(
                            &result.lines[block].text,
                            &typed_blocks[block],
                            &segments,
                            &result.lines[block].node_starts,
                        );
                    }
                }
                // CR 614.12c: the choice block of an anchor-word split.
                ast::Ability::AnchorWords(_) => {
                    let Some(anchor_words::Anchor::Choice(words)) = &anchors[block] else {
                        return Err(unsupported("compose.kind", "anchor-words"));
                    };
                    anchor_choices.insert(block, definition.static_abilities.len());
                    definition.static_abilities.push(StaticAbility {
                        functioning_zone: FunctioningZone::Battlefield,
                        effect: StaticEffect::ChooseOnEntry {
                            choice: kir::EntryChoiceSpec::Anchor {
                                options: words
                                    .iter()
                                    .map(|word| kir::AnchorOption {
                                        word: word.clone(),
                                        triggered: vec![],
                                    })
                                    .collect(),
                            },
                        },
                    });
                    labels.statics.push(label);
                }
                _ => {
                    return Err(unsupported(
                        "compose.kind",
                        "ability kind outside the block tables",
                    ));
                }
            }
            // Every block that lowered, keyword blocks included, must also
            // print exactly the choices, limits and conditions its AST
            // carries, sentence by sentence (`printed`). Checked once lowering
            // succeeded, so a block a table cannot lower keeps that blocker.
            printed::choices_printed(
                &result.lines[block].text,
                &typed_blocks[block],
                &segments,
                &result.lines[block].node_starts,
            )?;
            // CR 601.2c: the block's announced targets are the resolution's
            // block-relative slots.
            {
                let (program, first) = if definition.activated.len() > activated {
                    (definition.activated.last().map(|a| &a.program), 0)
                } else if definition.triggered.len() > triggered {
                    (definition.triggered.last().map(|t| &t.program), 0)
                } else if spell_kind {
                    (definition.spell.as_ref(), spell_targets)
                } else {
                    (None, 0)
                };
                let first = u32::try_from(first).map_err(|_| invalid("targets", "slot range"))?;
                let targets: Vec<TargetSpec> = program
                    .map(|p| {
                        p.targets
                            .iter()
                            .filter(|t| t.slot >= first)
                            .map(|t| TargetSpec {
                                slot: t.slot - first,
                                ..t.clone()
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                let reflexive = program
                    .and_then(|p| p.instructions.last())
                    .and_then(|i| match i {
                        Instruction::Kernel { node, source_block } if *source_block == label => {
                            node.resolution_followup().and_then(|(trigger, program)| {
                                matches!(trigger, kir::Node::Reflexive { .. })
                                    .then_some(program.targets.as_slice())
                            })
                        }
                        _ => None,
                    });
                resolution.target_slots_with_reflexive(
                    block,
                    &typed_blocks[block],
                    &targets,
                    reflexive,
                )?;
            }
            Ok(())
        })();
        let lowered = lowered.and_then(|()| match gated {
            Some((level, before)) => class::gate(
                &mut definition,
                &mut labels,
                before,
                "class",
                class::condition(Cmp::AtLeast, level),
                source_block(block)?,
                vec![],
            ),
            None => Ok(()),
        });
        let lowered = lowered.and_then(|()| match (&anchors[block], before) {
            (Some(anchor_words::Anchor::Option { choice, word }), Some(before)) => {
                let choice = anchor_choices
                    .get(choice)
                    .copied()
                    .ok_or_else(|| unsupported("compose.kind", "anchor-words:unlinked"))?;
                anchor_words::link_option(&mut definition, &before, choice, *word)
            }
            _ => Ok(()),
        });
        if let Err(failure) = lowered {
            match deferred.as_deref_mut() {
                Some(found) => {
                    // A partially lowered band cannot be gated. Keep its body's
                    // located refusal and continue accounting subsequent blocks.
                    band = None;
                    found.blocks.push((block_offset + block, failure));
                }
                None => return Err(failure),
            }
        }
    }
    if deferred.as_ref().is_some_and(|found| {
        found
            .blocks
            .last()
            .is_some_and(|(index, _)| *index >= block_offset)
    }) {
        return Err(unsupported("compose", BLOCKS_FAILED));
    }
    if let Some(last) = band {
        last.finish(&mut definition, &mut labels)?;
    }
    if has_mode_cost && definition.modal_spell.is_none() {
        return Err(unsupported(
            "keyword",
            "keyword:mode-cost:missing-modal-spell",
        ));
    }
    if definition
        .alternative_cost
        .as_ref()
        .is_some_and(|cost| cost.identity == mtg_contracts::OVERLOAD_COST)
    {
        definition.alternative_spell =
            Some(alternate_spell::replace_target_with_each(&definition)?);
    }
    // Checked once every block lowered, so a block that fails keeps its own
    // first blocker.
    let lines: Vec<String> = result.lines.iter().map(|l| l.text.clone()).collect();
    keywords::triggered_instances_printed(&lines, &typed_blocks)?;
    assemble::stars_defined(&definition.static_abilities, &stars)?;
    opening_hand::entry_admitted(&definition)?;
    labels.clauses = match seed {
        Some(seed) => seed.clauses(&definition, &labels, &result.lines, &typed_blocks),
        None => clauses::clauses(&definition, &labels, &result.lines, &typed_blocks),
    };
    Ok(assemble::finish(definition, labels))
}

/// The "when that mana is spent" rider of a printed mana ability.
fn spend_trigger_rider(
    sentences: &[ast::Sentence],
) -> Option<&ast::ManaSpendingRiderDelayedTrigger> {
    sentences
        .iter()
        .flat_map(|s| &s.steps)
        .filter_map(|step| match step {
            ast::Effect::AddMana(added) => added.riders.as_deref(),
            _ => None,
        })
        .flatten()
        .find_map(|rider| match rider {
            ast::ManaSpendingRider::DelayedTrigger(trigger) => Some(&**trigger),
            _ => None,
        })
}
