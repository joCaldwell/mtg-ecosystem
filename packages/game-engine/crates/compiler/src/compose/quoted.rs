use super::*;
use mtg_contracts::kir::GrantedAbility;

/// Where a static's quoted abilities lower: the static's block, its
/// installed tree and printed line, and the block's variable ids.
pub(super) struct QuotedSite<'a> {
    pub(super) card: &'a Card<'a>,
    pub(super) resolution: &'a resolution::Resolution,
    pub(super) block: usize,
    pub(super) tree: &'a ast::Ability,
    /// The static's printed (pre-canonical) typed block.
    pub(super) typed: &'a ast::Ability,
    pub(super) line: &'a SourceLine,
    pub(super) vars: &'a VarIds<'a>,
}

impl<'a> QuotedSite<'a> {
    /// The site of a sentence control inside the quote.
    fn control(&self, context: Context, trigger: Option<control::Trigger>) -> control::Site<'a> {
        control::Site {
            resolution: self.resolution,
            index: self.block,
            typed: self.typed,
            context,
            optional_sentence: false,
            vars: self.vars,
            trigger,
            targets: &[],
        }
    }
}

/// CR 113.10a: a quoted ability a static grants, lowered inside the quoted
/// frame (`references::quoted`): its source is the object that has it, and
/// the card's name in it is the grantor (CR 201.5a).
/// - A mana ability (CR 605.1a) is a complete mana ability with no
///   activation instructions; its "you" and its tap cost name the
///   recipient, so no card-specific source predicate applies.
/// - Any other activated ability (CR 602.1) lowers as a printed activation
///   does, checked against its own quoted text.
///
/// - A loyalty ability (CR 606.1) is an activated ability whose cost its
///   bracket prints and whose timing is a sorcery's (CR 606.3).
///
/// Any other quoted form rejects by name.
pub(super) fn quoted_ability(
    ability: &ast::Ability,
    site: &QuotedSite<'_>,
) -> Result<Vec<GrantedAbility>, Failure> {
    crate::references::quoted(|| quoted_frame(ability, site))
}

thread_local! {
    /// CR 113.10a, 611.2c: the block's resolving quoted grants, lowered at
    /// the block's site ([`ResolvingQuotes::install`]), by their typed
    /// ability. A lowerer may read a registered copy of a step
    /// (`references::Copied`), so a quote is found by value, not address.
    /// With each goes its printed text, when it is located.
    static RESOLVING: std::cell::RefCell<Vec<ResolvingQuote>> =
        const { std::cell::RefCell::new(Vec::new()) };
    /// The printed name of the face whose block lowers (CR 201.5).
    static NAME: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
    /// CR 111.3-111.4: the printed text of each quote of the one token the
    /// block creates ([`clauses::TokenQuotes`]), set and dropped with
    /// `RESOLVING`.
    static TOKEN_QUOTES: std::cell::RefCell<Option<clauses::TokenQuotes>> =
        const { std::cell::RefCell::new(None) };
}

type ResolvingQuote = (
    ast::Ability,
    Result<Vec<GrantedAbility>, Failure>,
    Option<String>,
);

/// The printed name of the face whose block lowers.
pub(crate) fn face_name() -> String {
    NAME.with(|name| name.borrow().clone())
}

/// The printed text of a quoted ability [`resolving_quoted`] finds.
pub(crate) fn quote_text(ability: &ast::Ability) -> Option<String> {
    RESOLVING.with(|lowered| {
        let lowered = lowered.borrow();
        (lowered.iter().find(|(quote, ..)| quote == ability)).and_then(|(.., text)| text.clone())
    })
}

/// A keyword as a line of its own prints it.
pub(crate) fn keyword_line(keyword: &ast::KeywordInstance) -> Option<String> {
    let phrase = printed_keywords::phrase(keyword)?;
    let mut letters = phrase.chars();
    Some((letters.next()?.to_uppercase().chain(letters)).collect())
}

/// The printed text of one keyword or quote of a token.
pub(crate) enum TokenText<'a> {
    Keyword(&'a ast::KeywordInstance),
    Quote(&'a ast::Ability),
}

/// The labels of a token recipe made of `parts`, each with the numbers of
/// mana, activated, triggered and static abilities it gave.
pub(crate) fn token_labels(parts: &[(TokenText<'_>, [usize; 4])]) -> Option<SourceLabels> {
    TOKEN_QUOTES.with(|quotes| clauses::token_labels(quotes.borrow().as_ref(), parts))
}

/// The block's resolving quoted grants while it lowers; dropped with it.
pub(super) struct ResolvingQuotes;

pub(super) fn quoted_abilities(
    grants: &[ast::GainedAbility],
) -> impl Iterator<Item = &ast::Ability> {
    grants.iter().filter_map(|grant| match grant {
        ast::GainedAbility::Quoted(quoted) => Some(&*quoted.ability),
        _ => None,
    })
}

impl ResolvingQuotes {
    /// Lowers each quoted ability a resolving "gains" or "becomes … with"
    /// step of the block grants, a token it creates has (CR 111.3) or a copy
    /// effect's exceptions add (CR 707.9a), innermost first, so a
    /// quote's own resolving grants are lowered before it. Two equal quotes
    /// in one block are refused by name: a copy could not tell which one it
    /// reads.
    pub(super) fn install<'t>(site: &QuotedSite<'t>) -> Self {
        let mut quotes = vec![];
        let copied = |changes: &'t Option<Vec<ast::CopyCharacteristicChange>>| {
            (changes.iter().flatten()).flat_map(|change| match change {
                ast::CopyCharacteristicChange::Abilities(change) => {
                    quoted_abilities(&change.abilities).collect()
                }
                _ => vec![],
            })
        };
        if let ast::Ability::Static(printed) = site.tree
            && let ast::StaticEffect::EntryCopy(copy) = &*printed.effect
        {
            quotes.extend(copied(&copy.changes));
        }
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
                    ast::TokenSpec::CopyOf(copy) => {
                        return quotes.extend(copied(&copy.copy_exceptions));
                    }
                    _ => return,
                },
                ast::Effect::Become(e) => {
                    return quotes.extend(copied(&e.spec.copy_exceptions));
                }
                ast::Effect::CopyStackObject(e) => {
                    return quotes.extend(copied(&e.copy_exceptions));
                }
                _ => return,
            };
            quotes.extend(quoted_abilities(grants));
        });
        RESOLVING.with(|lowered| lowered.borrow_mut().clear());
        for ability in quotes.into_iter().rev() {
            let repeated = RESOLVING.with(|lowered| {
                let mut lowered = lowered.borrow_mut();
                let found = lowered.iter_mut().find(|(quote, ..)| quote == ability);
                found.map(|(_, result, _)| {
                    *result = Err(unsupported(
                        "effects.steps",
                        "verb:gain-abilities:quoted:repeated",
                    ));
                })
            });
            if repeated.is_none() {
                let quote = resolving_quote(ability, site);
                let row = (ability.clone(), quote, clauses::quote_line(ability, site));
                RESOLVING.with(|lowered| lowered.borrow_mut().push(row));
            }
        }
        TOKEN_QUOTES.with(|quotes| *quotes.borrow_mut() = clauses::token_quotes(site));
        NAME.with(|name| site.card.name.clone_into(&mut name.borrow_mut()));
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
) -> Result<Vec<GrantedAbility>, Failure> {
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
    let quoted = |ability: &ast::Ability| quoted_frame(ability, site);
    let keyword = |grant: &ast::GainedAbility, affects: &kir::Scope| match granted_keyword(
        grant,
        affects,
        site.block as u32,
        site,
    )? {
        Some(recipe) if !recipe.pieces.is_empty() => {
            Err(unsupported("static", "static:quoted:keyword-ability"))
        }
        given => Ok(given),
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
            vars: site.vars,
            cause: &cause,
            sentences: &|_, _| Err(unsupported("static", "static:quoted:replacement-sentences")),
        },
    )
}

/// The lowered quoted ability a resolving step of the block grants.
pub(crate) fn resolving_quoted(ability: &ast::Ability) -> Result<Vec<GrantedAbility>, Failure> {
    RESOLVING
        .with(|lowered| {
            let lowered = lowered.borrow();
            let found = lowered.iter().find(|(quote, ..)| quote == ability);
            found.map(|(_, result, _)| result.clone())
        })
        .unwrap_or_else(|| {
            Err(unsupported(
                "effects.steps",
                "verb:gain-abilities:quoted:unlowered",
            ))
        })
}

fn quoted_frame(
    ability: &ast::Ability,
    site: &QuotedSite<'_>,
) -> Result<Vec<GrantedAbility>, Failure> {
    let quoted = || unsupported("static", "static:modifier:grant:quoted");
    if let ast::Ability::Static(ability) = ability {
        let given = quoted_static(ability, site)?;
        return Ok(given.into_iter().map(GrantedAbility::Static).collect());
    }
    if let ast::Ability::Triggered(triggered) = ability {
        return Ok(vec![GrantedAbility::Triggered(quoted_trigger(
            triggered, ability, site,
        )?)]);
    }
    if let ast::Ability::Loyalty(loyalty) = ability {
        let ast::AbilityLoyalty {
            cost,
            effects,
            restriction: None,
            cost_modifications: None,
            permission: None,
        } = loyalty.as_ref()
        else {
            return Err(quoted());
        };
        let (printed, header) = loyalty_header(cost)?;
        let (text, _) = quoted_text(quoted_path(ability, site)?, site)?;
        if modal::declared(effects)
            || text.split_once(": ").map(|(cost, _)| cost) != Some(&format!("[{printed}]"))
        {
            return Err(quoted());
        }
        let lowered = quoted_activation(ability, &header, effects, site)?;
        return Ok(vec![GrantedAbility::Activated(lowered)]);
    }
    let adds_mana = adds_mana(ability)?;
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
    let (timing, gates) = activation_restrictions::lower(None, restriction.as_deref(), &|_| {
        Err(unsupported(
            "static",
            "static:modifier:grant:quoted:gate-player",
        ))
    })?;
    let lower_all = |effects: &[ast::Sentence]| {
        let printed = quoted_costs(quoted_path(ability, site)?, site, costs)?;
        let header = activation_header(costs, timing, printed)?;
        let mut lowered = quoted_activation(ability, &header, effects, site)?;
        lowered.restriction = gates.clone();
        Ok(lowered)
    };
    let ability = if adds_mana {
        match mana_steps::split(effects, &lower_all)? {
            mana_steps::Block::Stack(ability) => ability,
            mana_steps::Block::Plain => {
                let peeled = control::peel(effects)?;
                if !peeled.is_plain() {
                    return Err(quoted());
                }
                let gate = activation_restrictions::mana_gate(
                    restriction.as_deref(),
                    timing,
                    gates.clone(),
                );
                let mana =
                    lower_mana_ability(costs, &peeled.sentences, gate, None, site.block, None)?;
                return Ok(vec![GrantedAbility::Mana(mana.ok_or_else(quoted)?)]);
            }
            mana_steps::Block::Mana(..) => return Err(quoted()),
        }
    } else {
        lower_all(effects)?
    };
    Ok(vec![GrantedAbility::Activated(ability)])
}

/// A quoted activated ability of this cost and timing, its sentence controls applied.
fn quoted_activation(
    ability: &ast::Ability,
    header: &ActivatedAbility,
    effects: &[ast::Sentence],
    site: &QuotedSite<'_>,
) -> Result<ActivatedAbility, Failure> {
    let path = quoted_path(ability, site)?;
    let peeled = control::peel_at(effects, path)?;
    let lower = |sentences: &[ast::Sentence]| activation(header, sentences, site.block, site.vars);
    let mut lowered = lower(&peeled.sentences)?;
    control::apply(
        &peeled,
        &site.control(Context::Activated, None),
        (&mut lowered.program.instructions, &lowered.program.targets),
        0,
        |prefix| Ok(lower(prefix)?.program.instructions),
    )?;
    site.resolution
        .quoted_target_slots(site.block, path, ability, &lowered.program.targets)?;
    let mut env = control_env(
        Context::Activated,
        lowered.functioning_zone,
        &lowered.program.targets,
        None,
    );
    env.granted = true;
    control::admitted(&peeled, &lowered.program.instructions, 0, &env)?;
    Ok(lowered)
}

/// CR 113.10a, 603.1: a quoted triggered ability lowers as a printed
/// trigger does, at its path in the static's account, and functions on the
/// battlefield. What the holder's own trigger cannot represent rejects by
/// name:
/// - a limit on its action (its rows are keyed by printed index) or a modal
///   body;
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
        trigger: _,
        effects,
        limit: _,
        variable_constraints,
        action_limit,
    } = triggered;
    if variable_constraints.is_some() || action_limit.is_some() {
        return Err(reject("fields"));
    }
    if modal::declared(effects) {
        return Err(reject("modal"));
    }
    let mut plain = triggered.clone();
    let (once, modifiers) = trigger_limit(&mut plain)?;
    // The references of the event are read from the copy without them.
    let plain = crate::references::copied(ability, ast::Ability::Triggered(Box::new(plain)));
    let ast::Ability::Triggered(plain) = &*plain else {
        return Err(reject("event"));
    };
    let event = &*plain.trigger;
    let path = quoted_path(ability, site)?;
    let (text, _) = quoted_text(path, site)?;
    let text = super::ability_word(ability_word, text)?;
    // CR 603.4: an "if" printed right after the event is the trigger's own
    // condition; the AST must say so.
    if condition.is_none()
        && (text.split_once(", ")).is_some_and(|(_, rest)| rest.starts_with("if "))
    {
        return Err(reject("intervening_if"));
    }
    let condition = condition.as_deref().map(|clause| (clause, &[][..]));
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
    let lower = |sentences: &[ast::Sentence]| {
        trigger(
            site.card,
            (event, None),
            &modifiers,
            sentences,
            condition,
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
    if mtg_contracts::kir::check_event(pattern, false, kir::Links::default()).is_err()
        || pattern.alternatives().any(|event| {
            event
                .object()
                .is_some_and(|pred| pred.is_ref(Ref::AttachedTo))
        })
    {
        return Err(reject("attachment"));
    }
    let roles = crate::operands::EventRoles::of(pattern);
    let zone = lowered.functioning_zone;
    control::apply(
        &peeled,
        &site.control(Context::Triggered, Some(control::Trigger { roles, zone })),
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
    control::admitted(&peeled, &lowered.program.instructions, 0, &env)?;
    finish_printed_trigger(&mut lowered, (once, false), modifiers.grouped, false)?;
    Ok(lowered)
}

/// CR 608.2c, 614.6: the sentences a static performs in place of a draw,
/// nested under their printed control as a triggered ability's are.
pub(super) fn replaced_draw(
    site: &QuotedSite<'_>,
    sentences: &[ast::Sentence],
    lower: &dyn Fn(&[ast::Sentence]) -> Result<SpellProgram, Failure>,
) -> Result<SpellProgram, Failure> {
    let peeled = control::peel_at(sentences, "/effect/replacement/replace")?;
    let mut program = lower(&peeled.sentences)?;
    control::apply(
        &peeled,
        &site.control(Context::Triggered, None),
        (&mut program.instructions, &program.targets),
        0,
        |prefix| Ok(lower(prefix)?.instructions),
    )?;
    Ok(program)
}

/// CR 113.10, 702.1: what a keyword a static grants gives the recipients
/// `affects` names, exactly what a printed one is ([`keywords::expand`]). One
/// that brings abilities is spelled in the static's own line where the grant
/// starts; a cost with words is granted in quotes ("Ward—Pay 2 life.").
/// `None` for a grant that is no keyword, and for protection.
pub(super) fn granted_keyword(
    grant: &ast::GainedAbility,
    affects: &kir::Scope,
    label: u32,
    site: &QuotedSite<'_>,
) -> Result<Option<keywords::Recipe>, Failure> {
    let keyword = match grant {
        ast::GainedAbility::Keyword(g) if g.keyword.keyword == "squad" => {
            return Err(unsupported("keyword", "keyword:squad:external-grant"));
        }
        ast::GainedAbility::Keyword(g)
            if g.protection_attachment_exception.is_none() && g.cost_definition.is_none() =>
        {
            &g.keyword
        }
        ast::GainedAbility::Quoted(quoted) => match &*quoted.ability {
            ast::Ability::Keywords(ability) if ability.keywords.len() == 1 => &ability.keywords[0],
            _ => return Ok(None),
        },
        _ => return Ok(None),
    };
    if keyword.keyword == "protection" {
        return Ok(None);
    }
    let recipe = keywords::expand(&keywords::Instance {
        keyword,
        holder: keywords::Holder::recipients(affects, site.card),
        block: label,
        line: None,
        mana_value: None,
    })?;
    if recipe.pieces.is_empty() {
        return Ok(Some(recipe));
    }
    let spelling = match keyword.cost.as_deref() {
        Some([ast::Cost::PayLife(life)]) => match &*life.amount {
            ast::Amount::Fixed(n) => Some(format!("{}—pay {} life", keyword.keyword, n.value)),
            _ => None,
        },
        _ => printed_keywords::phrase(keyword),
    };
    let spelling = spelling.ok_or_else(|| {
        unsupported(
            "static",
            format!("static:modifier:grant:keyword:{}:printed", keyword.keyword),
        )
    })?;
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
    let rest = rest.strip_prefix('"').unwrap_or(rest);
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
    Ok(Some(recipe))
}

fn quoted_unlocated() -> Failure {
    unsupported("static", "static:modifier:grant:quoted:unlocated")
}

/// The path of a quoted ability in the static's installed tree.
pub(super) fn quoted_path<'a>(
    ability: &ast::Ability,
    site: &QuotedSite<'a>,
) -> Result<&'a str, Failure> {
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

/// The text inside the quotation marks of the ability at `path`, and where
/// it starts in the line.
fn quoted_text<'a>(path: &str, site: &QuotedSite<'a>) -> Result<(&'a str, usize), Failure> {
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
    let text = &rest[..rest.find('"').ok_or_else(unlocated)?];
    Ok((text, site.line.text.len() - rest.len()))
}

/// CR 113.10a, 602.1a: scope cost evidence to the quoted ability's path
/// and measure its spans from the first byte inside the quotation marks.
fn quoted_costs<'a>(
    path: &'a str,
    site: &QuotedSite<'a>,
    original: &'a [ast::Cost],
) -> Result<costs::PrintedCosts<'a>, Failure> {
    let (text, offset) = quoted_text(path, site)?;
    Ok(costs::PrintedCosts {
        text,
        line: site.line,
        original,
        path,
        list: "costs",
        offset,
    })
}
