//! The printed clauses of a block against its AST, sentence by sentence.
//!
//! The resolution's span certificate assigns each printed byte range to the
//! AST fields that produced it. A choice, limit or condition is checked in
//! each certified segment against the AST of that segment's own fields, and
//! once more over the whole block, so a clause cannot be dropped, inverted or
//! moved to another sentence without the block rejecting:
//!
//! * "may" (CR 608.2d): an `optional` step or `optional-group`; a play or
//!   cast permission or additional land play (CR 305.2, 601.3); "you may
//!   choose the same mode more than once" and "you may choose both instead"
//!   of a modal step (CR 700.2d); "any player may activate" (CR 602.2).
//! * "if": a sentence condition of kind `if`, an intervening-if (CR 603.4)
//!   or restriction (CR 602.5b) condition ("if A or if B" is one), a conditional mode count, the
//!   conditional replacement of a countered spell (CR 701.6), a created
//!   replacement (CR 614.1) and an "if able" requirement (CR 508.1d,
//!   509.1c), a static replacement (CR 614.1a) and a per-event static
//!   prevention (CR 615.10). In a static block a kindless condition is printed "if", "as
//!   long as" or "during" (CR 611.3a), so those phrases count together.
//! * "while" in the certified trigger event: the event's own condition
//!   (CR 603.2), `trigger/gate/condition`. Elsewhere "while" is no clause.
//! * "unless": a condition of kind `unless`; "if" and "unless" never stand
//!   in for each other.
//! * "up to" (CR 601.2c, 700.2): an `upTo` operand or a chosen count whose
//!   minimum is zero.
//! * CR 118.12: "If [a player] does" is `you-do`, "If [a player] doesn't" is
//!   `you-dont`.
//!
//! Reminder text and quoted abilities are not the block's own words. Card
//! names and literal operands are the parser's certified AST, not re-read
//! here.
//!
//! Pinned Comprehensive Rules 2026-09-25:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use ast::{PrintedCarrier, PrintedClause};
use resolution::AbilityPaths;

mod action_operands;
pub(super) use action_operands::action_operands;

fn disagrees() -> Failure {
    unsupported(
        "compose.effects",
        "printed choice, limit or condition disagrees with the AST",
    )
}

/// The block's own words, lowercased: no reminder text, no quoted ability.
fn rules_text(line: &str) -> String {
    let mut out = String::new();
    let (mut reminder, mut quoted) = (0usize, false);
    for c in line.chars() {
        match c {
            '(' if !quoted => reminder += 1,
            ')' if !quoted => reminder = reminder.saturating_sub(1),
            '"' if reminder == 0 => quoted = !quoted,
            '\u{2019}' if reminder == 0 && !quoted => out.push('\''),
            _ if reminder == 0 && !quoted => out.extend(c.to_lowercase()),
            _ => {}
        }
    }
    out
}

/// CR 107.1, 207.2c: decimal quantities need an integer operand in the
/// block. Mana symbols, reminder text, quoted abilities, and a separately
/// certified ability word are outside this decimal check.
pub(super) fn numbers_printed(
    line: &str,
    ability: &ast::Ability,
    segments: &[(Vec<String>, usize, usize)],
) -> Result<(), Failure> {
    let line = match segments.first() {
        Some((fields, 0, end)) if fields == &["/abilityWord"] => &line[*end..],
        _ => line,
    };
    let (mut reminder, mut braces, mut quoted) = (0usize, 0usize, false);
    let digits: String = line
        .chars()
        .map(|c| {
            let outside = reminder == 0 && braces == 0 && !quoted;
            match c {
                '(' if !quoted => reminder += 1,
                ')' if !quoted => reminder = reminder.saturating_sub(1),
                '"' if reminder == 0 => quoted = !quoted,
                '{' => braces += 1,
                '}' => braces = braces.saturating_sub(1),
                _ if outside && c.is_ascii_digit() => return c,
                _ => {}
            }
            ' '
        })
        .collect();
    let mut printed = digits.split_whitespace().peekable();
    if printed.peek().is_none() {
        return Ok(());
    }
    let mut available = BTreeSet::new();
    ability.visit_printed(|_, fact| {
        if let PrintedCarrier::Number(n) = fact {
            available.insert(n.unsigned_abs().to_string());
        }
    });
    if printed.all(|n| available.contains(n)) {
        Ok(())
    } else {
        Err(unsupported(
            "compose.effects",
            "a printed number is absent from the AST",
        ))
    }
}

/// CR 701.47a: bind the creature type and the fixed count or X to the action's own
/// certified clause, rather than accepting a number from elsewhere.
pub(super) fn amass_printed(
    line: &str,
    ability: &ast::Ability,
    segments: &[(Vec<String>, usize, usize)],
) -> Result<(), Failure> {
    let mut result = Ok(());
    ability.visit_nodes(|path, node| {
        let ast::AbilityNode::Effect(ast::Effect::Amass(amass)) = node else {
            return;
        };
        let amount = match amass.amount.as_ref() {
            ast::Amount::Fixed(value) => value.value.to_string(),
            ast::Amount::X(_) => "x".to_owned(),
            _ => return,
        };
        let subtype = format!("{}s", amass.subtype.to_lowercase());
        let matching = segments
            .iter()
            .filter(|(fields, _, _)| fields.iter().any(|field| contains_path(field, path)));
        let mut clauses = matching.flat_map(|(_, start, end)| {
            let text = rules_text(&line[*start..*end]);
            let words: Vec<_> = text
                .split(|c: char| !c.is_ascii_alphanumeric())
                .filter(|word| !word.is_empty())
                .collect();
            words
                .windows(3)
                .filter(|phrase| phrase[0] == "amass")
                .map(|phrase| phrase[1] == subtype && phrase[2] == amount)
                .collect::<Vec<_>>()
        });
        if clauses.next() != Some(true) || clauses.next().is_some() {
            result = Err(unsupported(path, "printed:amass:subtype-and-count"));
        }
    });
    result
}

/// CR 109.5, 608.2d: R5 drops the chooser from "you may have [player]
/// [draw/gain/lose/mill]." Recover it for a single evaluated step from its
/// certified sentence. The original archived AST remains intact.
pub(super) fn bind_evaluated_choosers(
    effects: &mut [ast::Sentence],
    line: &str,
    segments: &[(Vec<String>, usize, usize)],
) {
    for (fields, start, end) in segments {
        let [field] = fields.as_slice() else { continue };
        let Some(index) = field
            .strip_prefix("/effects/")
            .and_then(|index| index.parse::<usize>().ok())
        else {
            continue;
        };
        if !rules_text(&line[*start..*end])
            .trim_start()
            .starts_with("you may have ")
        {
            continue;
        }
        let Some([step]) = effects
            .get_mut(index)
            .map(|sentence| sentence.steps.as_mut_slice())
        else {
            continue;
        };
        let (optional, chooser) = match step {
            ast::Effect::Draw(draw) => (draw.optional, &mut draw.decided_by),
            ast::Effect::Variant99(life) => (life.optional, &mut life.decided_by),
            ast::Effect::Mill(mill) => (mill.optional, &mut mill.decided_by),
            _ => continue,
        };
        if optional.is_some() && chooser.is_none() {
            *chooser = Some(Box::new(ast::PlayerRef::You(Box::new(
                ast::PlayerRefYou {},
            ))));
        }
    }
}

#[derive(Default, PartialEq, Debug)]
struct Counts {
    may: usize,
    condition: usize,
    unless: usize,
    limit: usize,
    unbounded_targets: usize,
    /// CR 601.2b, 608.2d: "any number of" chosen in an announcement or
    /// as a step resolves.
    unbounded_choices: usize,
    duration: usize,
    /// CR 614.1a, 615.10: the replacement or prevention's event clause.
    would: usize,
}

/// CR 603.2: each "while" printed in a trigger event's certified span.
fn event_whiles(text: &str) -> usize {
    text.split(|c: char| !c.is_alphabetic())
        .filter(|word| *word == "while")
        .count()
}

/// The printed words of `text` (already [`rules_text`]).
fn printed(text: &str, statics: bool) -> Counts {
    // Phrases inside one clause: "rounded up, to you" is not "up to".
    let phrases = |phrase: &[&str]| -> usize {
        text.split(|c: char| !(c.is_alphabetic() || c == ' '))
            .map(|clause| {
                let clause: Vec<&str> = clause.split_whitespace().collect();
                clause
                    .windows(phrase.len())
                    .filter(|w| *w == phrase)
                    .count()
            })
            .sum()
    };
    let words = |word: &str| phrases(&[word]);
    let static_conditions = if statics {
        phrases(&["as", "long", "as"]) + words("during")
    } else {
        0
    };
    // A replacement or per-event prevention prints its event as "if ...
    // would ..." within one clause. CR 106.12b also permits a static mana
    // replacement to name the tap event directly in its "if" clause.
    let would = text
        .split(['.', ',', ';', ':', '\u{2014}'])
        .map(|clause| {
            let words: Vec<&str> = clause
                .split(|c: char| !(c.is_alphabetic() || c == '\''))
                .filter(|w| !w.is_empty())
                .collect();
            (0..words.len())
                .filter(|&i| {
                    let event = &words[i + 1..];
                    words[i] == "if"
                        && (event.contains(&"would")
                            || (statics
                                && event.ends_with(&["for", "mana"])
                                && event.iter().any(|word| matches!(*word, "tap" | "tapped"))))
                })
                .count()
        })
        .sum::<usize>();
    Counts {
        may: words("may"),
        // "if A or if B" is one disjunctive condition (CR 602.5b).
        condition: (words("if") + static_conditions)
            .saturating_sub(would)
            .saturating_sub(phrases(&["or", "if"])),
        would,
        unless: words("unless"),
        limit: phrases(&["up", "to"]),
        unbounded_targets: phrases(&["any", "number", "of", "target"]),
        // CR 509.1b: "can block any number of creatures" is a blocking
        // permission, not a choice.
        unbounded_choices: phrases(&["any", "number", "of"])
            - phrases(&["any", "number", "of", "target"])
            - phrases(&["block", "any", "number", "of"]),
        duration: if statics {
            0
        } else {
            phrases(&["as", "long", "as"])
        },
    }
}

fn conditional_mana_rider(step: &ast::Effect) -> bool {
    let ast::Effect::AddMana(mana) = step else {
        return false;
    };
    crate::rules::lower_spend_rule(mana.restriction.as_deref(), mana.riders.as_deref(), None)
        .is_ok_and(|rule| rule.is_some_and(|rule| rule.permits_resolution_payment()))
}

fn contains_path(field: &str, path: &str) -> bool {
    path == field
        || path
            .strip_prefix(field)
            .is_some_and(|tail| tail.starts_with('/'))
}

/// The window of a prohibition, if it prints one ("during your turn").
fn prohibition_window(x: &ast::GameProhibition) -> Option<&ast::ProhibitionWindow> {
    match x {
        ast::GameProhibition::Variant0(x) => x.when.as_deref(),
        ast::GameProhibition::Activate(x) => x.when.as_deref(),
        ast::GameProhibition::CausedAction(x) => x.when.as_deref(),
        ast::GameProhibition::EnterBattlefield(x) => x.when.as_deref(),
        ast::GameProhibition::PreventDamage(x) => x.when.as_deref(),
    }
}

/// CR 611.3, 601.2i: this clause limits use of a static permission.
fn own_turn_cast_limit(ability: &ast::Ability) -> bool {
    matches!(ability, ast::Ability::Static(block)
        if matches!(&*block.effect, ast::StaticEffect::PlayPermission(permission)
            if matches!(permission.permission.use_limit.as_deref(),
                Some(ast::CardPlayInstructionUseLimit::Turn(limit))
                    if limit.maximum == 1 && limit.during == ast::CardPlayInstructionUseLimitTurnDuring::Your)))
}

struct Carriers {
    clauses: Vec<(String, PrintedClause)>,
    /// CR 113.10a: the outermost quoted abilities. Each is printed between
    /// its own quotation marks, so a field outside one never counts it.
    quoted: Vec<String>,
    unbounded: BTreeSet<String>,
    /// Untargeted counts with no maximum.
    unbounded_choices: BTreeSet<String>,
}

impl Carriers {
    fn new(ability: &ast::Ability, paths: &AbilityPaths<'_>) -> Self {
        let mut clauses = Vec::new();
        ability.visit_printed(|path, fact| match fact {
            PrintedCarrier::Clause(clause) => clauses.push((path.to_owned(), clause)),
            PrintedCarrier::Number(0) if path.ends_with("/minimum") || path.ends_with("/min") => {
                clauses.push((path.to_owned(), PrintedClause::Limit));
            }
            _ => {}
        });
        // CR 508.1d: "can't attack you unless their controller pays" is
        // an attack cost, read whole by its lowerer.
        if resolution::closed_attack_cost(ability).is_some() {
            clauses.push(("/effect/rule/who".to_owned(), PrintedClause::Unless));
        }
        // CR 602.5, 605.1a: "can't be activated unless they're mana
        // abilities" is the prohibited abilities' `manaAbility: false`.
        ability.visit_operands(|path, node| {
            // A mandatory "choose both instead" has a condition and no
            // permission. The modal lowerer certifies its exact header.
            if let ast::AbilityNode::Effect(ast::Effect::Modal(modal)) = node
                && modal.conditional_count.as_ref().is_some_and(|alternate| {
                    super::costs::this_spell_cost_paid(&alternate.condition)
                })
            {
                let clause_path = format!("{path}/conditionalCount");
                clauses.retain(|(at, clause)| {
                    at != &clause_path || !matches!(clause, PrintedClause::May)
                });
            }
            // CR 103.6a: "If this card is in your opening hand, you may
            // begin the game with it on the battlefield" prints the action's
            // condition and its choice.
            if let ast::AbilityNode::StaticEffect(ast::StaticEffect::BeginOnBattlefield(_)) = node {
                clauses.push((format!("{path}/static"), PrintedClause::Condition));
                clauses.push((format!("{path}/static"), PrintedClause::May));
            }
            // CR 103.6b: "You may reveal this card from your opening hand.
            // If you do, ..." prints the action's choice and its "if you do".
            if let ast::AbilityNode::StaticEffect(ast::StaticEffect::Reveal(_)) = node {
                clauses.push((format!("{path}/static"), PrintedClause::May));
                clauses.push((format!("{path}/effects"), PrintedClause::Condition));
            }
            // "During your turn, your opponents can't cast spells or
            // activate abilities of ...": the parser repeats one fronted
            // window on each prohibition of the group. It is printed once,
            // so only the first carries it; windows that differ each count.
            if let ast::AbilityNode::StaticEffect(ast::StaticEffect::Group(group)) = node {
                let windows: Vec<_> = group
                    .effects
                    .iter()
                    .map(|member| match member {
                        ast::StaticEffect::Prohibit(x) => prohibition_window(&x.prohibition),
                        _ => None,
                    })
                    .collect();
                if let [Some(first), rest @ ..] = windows.as_slice()
                    && !rest.is_empty()
                    && rest.iter().all(|window| window == &Some(*first))
                {
                    let repeated: Vec<String> = (1..windows.len())
                        .map(|i| format!("{path}/effects/{i}/prohibition/when"))
                        .collect();
                    clauses.retain(|(at, clause)| {
                        !matches!(clause, PrintedClause::Condition) || !repeated.contains(at)
                    });
                }
            }
            if let ast::AbilityNode::StaticEffect(ast::StaticEffect::Prohibit(x)) = node
                && let ast::GameProhibition::Activate(x) = &*x.prohibition
                && let ast::ObjectRef::Each(each) = &*x.abilities
                && each.filter.mana_ability == Some(false)
            {
                clauses.push((
                    format!("{path}/prohibition/abilities/filter/manaAbility"),
                    PrintedClause::Unless,
                ));
            }
        });
        if own_turn_cast_limit(ability) {
            clauses.push((
                "/effect/permission/useLimit".to_owned(),
                PrintedClause::Condition,
            ));
        }
        let mut unbounded = BTreeSet::new();
        let mut unbounded_choices = BTreeSet::new();
        for (path, node) in paths.nodes() {
            match node {
                // CR 608.2d: likewise "any number of spells" chosen while
                // the step resolves.
                ast::AbilityNode::Object(ast::ObjectRef::Filter(chosen))
                    if chosen.up_to.is_none()
                        && matches!(&*chosen.count, ast::Amount::Chosen(count)
                            if count.minimum == 0 && count.maximum.is_none()) =>
                {
                    unbounded_choices.insert(format!("{path}/count"));
                }
                // CR 107.1c, 601.2b, 602.2b: a chosen removal count
                // carries the unbounded choice printed in the cost.
                ast::AbilityNode::Cost(ast::Cost::RemoveCounters(removal))
                    if matches!(removal.count.as_ref(),
                        ast::CostRemoveCountersCount::Amount(count)
                        if matches!(count.as_ref(), ast::Amount::Chosen(chosen)
                            if chosen.minimum == 0 && chosen.maximum.is_none())) =>
                {
                    unbounded_choices.insert(format!("{path}/count"));
                }
                ast::AbilityNode::Object(ast::ObjectRef::Target(target)) => {
                    // CR 601.2c: no maximum distinguishes "any number of
                    // target" from an explicit zero-minimum "up to".
                    if matches!(&*target.count, ast::Amount::Chosen(count)
                        if count.minimum == 0 && count.maximum.is_none())
                    {
                        unbounded.insert(format!("{path}/count"));
                    }
                }
                ast::AbilityNode::Effect(effect) if conditional_mana_rider(effect) => {
                    // CR 106.6: the rider's if belongs to the spend.
                    clauses.push((format!("{path}/riders"), PrintedClause::Condition));
                }
                // CR 705.2: "if you win/lose the flip" ("if it comes up
                // heads/tails") prints each outcome of a flip.
                ast::AbilityNode::Effect(ast::Effect::FlipCoin(flip)) => {
                    for k in 0..flip.outcomes.as_ref().map_or(0, Vec::len) {
                        clauses.push((
                            format!("{path}/outcomes/{k}/effects/0"),
                            PrintedClause::Condition,
                        ));
                    }
                }
                // CR 608.2d: "you may [Y] instead" is the alternative's
                // printed choice, folded by the parser into the step.
                ast::AbilityNode::Effect(ast::Effect::SelfReplacement(step))
                    if step.replacement_choice.is_some() =>
                {
                    clauses.push((format!("{path}/replacementChoice"), PrintedClause::May));
                }
                _ => {}
            }
        }
        let mut quoted: Vec<String> = Vec::new();
        for (path, node) in paths.nodes() {
            if matches!(node, ast::AbilityNode::Ability(_))
                && !path.is_empty()
                && !quoted.iter().any(|outer| contains_path(outer, path))
            {
                quoted.push(path.to_owned());
            }
        }
        Self {
            clauses,
            quoted,
            unbounded,
            unbounded_choices,
        }
    }

    /// Whether `path` is printed in `field`'s text: inside it, and not
    /// inside a quoted ability that `field` lies outside.
    fn counts(&self, field: &str, path: &str) -> bool {
        contains_path(field, path)
            && !self
                .quoted
                .iter()
                .any(|quote| contains_path(quote, path) && !contains_path(quote, field))
    }

    /// The clauses `field` carries, less those `separate` fields (other
    /// certified segments nested in it) print themselves.
    fn add(&self, field: &str, separate: &[&str], found: &mut Counts) {
        found.unbounded_targets += self
            .unbounded
            .iter()
            .filter(|p| self.counts(field, p))
            .count();
        found.unbounded_choices += self
            .unbounded_choices
            .iter()
            .filter(|p| self.counts(field, p))
            .count();
        for (path, clause) in &self.clauses {
            if !self.counts(field, path) || separate.iter().any(|s| contains_path(s, path)) {
                continue;
            }
            match clause {
                PrintedClause::May => found.may += 1,
                PrintedClause::Condition => found.condition += 1,
                PrintedClause::Unless => found.unless += 1,
                PrintedClause::Limit => {
                    // The count itself is unbounded. A field certifying
                    // only the minimum still identifies the numeric leaf.
                    if path == field
                        || !path.strip_suffix("/minimum").is_some_and(|count| {
                            self.unbounded.contains(count) || self.unbounded_choices.contains(count)
                        })
                    {
                        found.limit += 1;
                    }
                }
                PrintedClause::Duration => found.duration += 1,
                PrintedClause::Would => found.would += 1,
            }
        }
    }
}

/// CR 113.10a: a quoted ability prints exactly the choices, limits and
/// conditions its subtree carries, in its own text between its quotation
/// marks, plus the "while" of its own trigger event's certified spans.
fn quotes_printed(
    line: &str,
    paths: &AbilityPaths<'_>,
    carriers: &Carriers,
    segments: &[(Vec<String>, usize, usize)],
    starts: &BTreeMap<String, Option<usize>>,
) -> Result<(), Failure> {
    for quote in &carriers.quoted {
        let mut found = Counts::default();
        carriers.add(quote, &[], &mut found);
        let Some(text) = starts
            .get(quote)
            .copied()
            .flatten()
            .and_then(|start| line.get(start..))
            .map(|rest| rest.strip_prefix('"').unwrap_or(rest))
            .and_then(|rest| rest.find('"').map(|end| &rest[..end]))
        else {
            // An unlocated quote may carry nothing to print.
            if found == Counts::default() {
                continue;
            }
            return Err(disagrees());
        };
        let statics = matches!(paths.ability(quote), Some(ast::Ability::Static(_)));
        let mut expected = printed(&rules_text(text), statics);
        let trigger = format!("{quote}/trigger");
        let mut seen = Vec::new();
        for (fields, start, end) in segments {
            if fields.iter().any(|field| contains_path(&trigger, field))
                && !seen.contains(&(start, end))
            {
                seen.push((start, end));
                let piece = line
                    .get(*start..*end)
                    .ok_or_else(|| invalid("resolution.spans", "segment outside the block"))?;
                expected.condition += event_whiles(&rules_text(piece));
            }
        }
        if expected != found {
            return Err(disagrees());
        }
    }
    Ok(())
}

/// CR 118.12: an "if [player] does / doesn't / can't" sentence prints the
/// outcome its AST condition reads: "If [a player] do/does," "... don't/
/// doesn't/do not/does not," or "... can't/cannot,".
fn outcome_printed(text: &str, condition: Option<&ast::Condition>) -> Result<(), Failure> {
    use ast::PlayerFilterPrecedingAction as O;
    let Some((_, outcome)) = condition.and_then(super::control::decision_read) else {
        return Ok(());
    };
    let clause = text
        .trim_start()
        .strip_prefix("if ")
        .and_then(|rest| rest.split_once(','))
        .map(|(clause, _)| clause.trim_end());
    let negative = |c: &str| {
        ["don't", "doesn't", "do not", "does not"]
            .iter()
            .any(|n| c.ends_with(n))
    };
    let positive = |c: &str| c.ends_with(" do") || c.ends_with(" does");
    let unable = |c: &str| c.ends_with(" can't") || c.ends_with(" cannot");
    match (clause, outcome) {
        (Some(c), O::Performed) if positive(c) => Ok(()),
        (Some(c), O::NotPerformed) if negative(c) => Ok(()),
        (Some(c), O::Unable) if unable(c) => Ok(()),
        _ => Err(disagrees()),
    }
}

/// CR 614.1c: the tapped entrant is the outcome of declining the entry choice.
fn entry_decline_printed(text: &str, ability: &ast::Ability) -> Result<(), Failure> {
    if !matches!(ability, ast::Ability::Static(block)
        if matches!(&*block.effect, ast::StaticEffect::EntryChoice(_)))
    {
        return Ok(());
    }
    let mut sentences = text.split_terminator('.').map(str::trim);
    let _ = sentences.next();
    if matches!(
        sentences.next(),
        Some("if you don't, it enters tapped" | "if you don't, this land enters tapped")
    ) && sentences.next().is_none()
    {
        Ok(())
    } else {
        Err(disagrees())
    }
}

/// Every printed choice, limit and condition is carried by the AST exactly
/// once, with its polarity, in the certified segment that prints it, and the
/// AST carries no unprinted one. `segments` are the block's certified spans
/// (fields, byte range) over `line`.
pub(super) fn choices_printed(
    line: &str,
    ability: &ast::Ability,
    segments: &[(Vec<String>, usize, usize)],
    starts: &BTreeMap<String, Option<usize>>,
) -> Result<(), Failure> {
    let statics = matches!(ability, ast::Ability::Static(_));
    let paths = AbilityPaths::new(ability);
    let carriers = Carriers::new(ability, &paths);
    quotes_printed(line, &paths, &carriers, segments, starts)?;
    let mut found = Counts::default();
    carriers.add("", &[], &mut found);
    let text = rules_text(line);
    entry_decline_printed(&text, ability)?;
    if own_turn_cast_limit(ability)
        && !text.starts_with("once during each of your turns, you may cast ")
    {
        return Err(disagrees());
    }
    let event_span = |fields: &[String]| {
        fields
            .iter()
            .any(|field| field == "/trigger" || field.starts_with("/trigger/"))
    };
    let mut expected = printed(&text, statics);
    for (index, (fields, start, end)) in segments.iter().enumerate() {
        if event_span(fields)
            && !segments[..index]
                .iter()
                .any(|(_, s, e)| (s, e) == (start, end))
        {
            let piece = line
                .get(*start..*end)
                .ok_or_else(|| invalid("resolution.spans", "segment outside the block"))?;
            expected.condition += event_whiles(&rules_text(piece));
        }
    }
    if expected != found {
        return Err(disagrees());
    }
    for (index, (fields, ..)) in segments.iter().enumerate() {
        // A segment naming the whole block is the whole-block check above.
        if fields.iter().any(String::is_empty)
            || segments[..index]
                .iter()
                .any(|(earlier, ..)| earlier == fields)
        {
            continue;
        }
        // Segments certifying the same fields are one clause printed in
        // discontinuous pieces ("{T}: ... Activate only if ..."): their
        // words are counted together, never once per piece.
        let mut text = String::new();
        for (_, start, end) in segments.iter().filter(|(other, ..)| other == fields) {
            let piece = line
                .get(*start..*end)
                .ok_or_else(|| invalid("resolution.spans", "segment outside the block"))?;
            text.push_str(&rules_text(piece));
            text.push('|');
        }
        let mut found = Counts::default();
        for field in fields {
            // CR 614.15: the parser certifies the original sentence at the
            // sentence path and the later "instead" clause at its step path.
            let replacement_path = format!("{field}/steps/0");
            let folded = paths.sentence(field).is_some_and(|sentence| {
                let ast::Sentence {
                    condition: None,
                    condition_kind: None,
                    condition_position: None,
                    steps,
                    otherwise: None,
                    bindings: None,
                    after_conditional: None,
                } = sentence
                else {
                    return false;
                };
                matches!(steps.as_slice(), [ast::Effect::SelfReplacement(_)])
            });
            let names = |path: &str| {
                segments
                    .iter()
                    .any(|(fields, ..)| fields.iter().any(|field| field == path))
            };
            if folded && names(&replacement_path) {
                carriers.add(&format!("{replacement_path}/original"), &[], &mut found);
            } else {
                // A clause counts in the innermost certified field holding
                // it: R5 assigns the production sentence and its CR 106.6
                // conditional rider to independent certified ranges, and a
                // flip's outcome sentences print their own conditions (CR
                // 705.2).
                let nested: Vec<&str> = segments
                    .iter()
                    .flat_map(|(fields, ..)| fields)
                    .map(String::as_str)
                    .filter(|other| *other != field && contains_path(field, other))
                    .collect();
                carriers.add(field, &nested, &mut found);
            }
            if matches!(paths.effect(field), Some(ast::Effect::SelfReplacement(_)))
                && !text
                    .split(|c: char| !c.is_alphabetic())
                    .any(|word| word == "instead")
            {
                return Err(disagrees());
            }
            outcome_printed(&text, paths.condition(&format!("{field}/condition")))?;
        }
        let mut expected = printed(&text, statics);
        if event_span(fields) {
            expected.condition += event_whiles(&text);
        }
        if expected != found {
            return Err(disagrees());
        }
    }
    Ok(())
}

/// CR 603.4: "When/Whenever/At [trigger event], if [condition], [effect]" is
/// an intervening-if clause, checked as the ability triggers and again on
/// resolution. It must be the block's own trigger condition; a sentence
/// condition would only be read on resolution (CR 608.2a). The clause is an
/// "if" printed immediately after the certified trigger header span,
/// however many commas that event contains. The header names `/trigger` and
/// may also certify the intervening condition, a trigger limit or other
/// header fields; a header that certifies `/condition` printed the clause
/// as the trigger's own condition.
pub(super) fn intervening_if(
    line: &str,
    ability: &ast::Ability,
    segments: &[(Vec<String>, usize, usize)],
) -> Result<(), Failure> {
    let has_condition =
        matches!(ability, ast::Ability::Triggered(trigger) if trigger.condition.is_some());
    let (fields, _, end) = segments
        .iter()
        .find(|(fields, ..)| fields.iter().any(|f| f == "/trigger"))
        .ok_or_else(|| unsupported("resolution.spans", "no certified trigger event span"))?;
    if fields.iter().any(|f| f == "/condition") {
        return if has_condition {
            Ok(())
        } else {
            Err(invalid("resolution.spans", "segment names a missing field"))
        };
    }
    let after = line
        .get(*end..)
        .ok_or_else(|| invalid("resolution.spans", "segment outside the block"))?;
    let after = after.trim_start().trim_start_matches(',').trim_start();
    if after.to_lowercase().starts_with("if ") && !has_condition {
        return Err(unsupported(
            "abilities.condition",
            "printed intervening if outside the trigger condition",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn ability(value: Value) -> ast::Ability {
        serde_json::from_value(value).unwrap()
    }

    fn span(line: &str, field: &str, text: &str) -> (Vec<String>, usize, usize) {
        let start = line.find(text).unwrap();
        (vec![field.to_owned()], start, start + text.len())
    }

    #[test]
    fn only_semantic_numbers_support_printed_decimals() {
        let ability = ability(json!({
            "kind":"spell",
            "abilityWord":"Choice 9",
            "effects":[{"steps":[{"effect":"optional-group","who":{"player":"you"},
                "steps":[{"effect":"draw","who":{"player":"you"},
                    "amount":{"amount":"fixed","value":2}}]}]}]
        }));
        assert!(numbers_printed("You may draw 2 cards.", &ability, &[]).is_ok());
        assert!(numbers_printed("You may draw 9 cards.", &ability, &[]).is_err());
        assert!(numbers_printed("You may draw 02 cards.", &ability, &[]).is_err());
        assert!(numbers_printed("({9}) \"Draw 9 cards.\" {9}", &ability, &[]).is_ok());
        let line = "Choice 9 — You may draw 2 cards.";
        let segments = [span(line, "/abilityWord", "Choice 9 —")];
        assert!(numbers_printed(line, &ability, &segments).is_ok());
    }

    #[test]
    fn a_signed_counter_name_supplies_its_printed_components() {
        let block = |kind| {
            ability(json!({
                "kind":"spell",
                "effects":[{"steps":[{"effect":"put-counters",
                    "on":{"ref":"each","filter":{"types":["creature"]}},
                    "count":{"amount":"fixed","value":1},"counter":{"type":kind}}]}]
            }))
        };
        let line = "Put a +0/+1 counter on each creature.";
        assert!(numbers_printed(line, &block("+0/+1"), &[]).is_ok());
        assert!(numbers_printed(line, &block("counter0"), &[]).is_err());
    }

    #[test]
    fn evaluated_causative_choice_uses_its_own_certified_sentence() {
        let ast::Ability::Spell(mut spell) = ability(json!({"kind":"spell","effects":[
            {"steps":[{"effect":"lose-life","who":{"player":"target-player"},
                "amount":{"amount":"fixed","value":1},"optional":true}]},
            {"steps":[{"effect":"gain-life","who":{"player":"target-player"},
                "amount":{"amount":"fixed","value":1},"optional":true}]}
        ]})) else {
            panic!("spell fixture");
        };
        let controller = "You may have target player lose 1 life.";
        let other = "Target player may gain 1 life.";
        let line = format!("{controller} {other}");
        let segments = [
            span(&line, "/effects/0", controller),
            span(&line, "/effects/1", other),
        ];
        bind_evaluated_choosers(&mut spell.effects, &line, &segments);
        let ast::Effect::Variant99(lose) = &spell.effects[0].steps[0] else {
            panic!("life fixture");
        };
        assert!(matches!(
            lose.decided_by.as_deref(),
            Some(ast::PlayerRef::You(_))
        ));
        let ast::Effect::Variant99(gain) = &spell.effects[1].steps[0] else {
            panic!("life fixture");
        };
        assert!(gain.decided_by.is_none());
    }

    /// CR 611.3a: "During your turn, your opponents can't cast spells or
    /// activate abilities of creatures." The parser repeats the one fronted
    /// window on both prohibitions, and it is printed once. Two different
    /// windows still need two printed phrases.
    #[test]
    fn a_window_shared_by_a_prohibition_group_is_printed_once() {
        let group = |second: Value| {
            ability(
                json!({"kind": "static", "effect": {"static": "group", "effects": [
                    {"static": "prohibit", "prohibition": {"prohibition": "cast",
                        "who": {"player": "each-opponent"},
                        "what": {"ref": "each", "filter": {"cls": "spell"}},
                        "when": {"during": "turn", "whose": {"player": "you"}}}},
                    {"static": "prohibit", "prohibition": {"prohibition": "activate",
                        "who": {"player": "each-opponent"},
                        "abilities": {"ref": "each", "filter": {"cls": "ability",
                            "abilityKind": "activated",
                            "abilitySource": {"ref": "each", "filter": {"types": ["creature"]}}}},
                        "when": second}},
                ]}}),
            )
        };
        let whole = |line: &str| [(vec![String::new()], 0, line.len())];
        let line = "During your turn, your opponents can't cast spells or activate abilities of creatures.";
        let shared = group(json!({"during": "turn", "whose": {"player": "you"}}));
        assert!(choices_printed(line, &shared, &whole(line), &BTreeMap::new()).is_ok());
        let other = group(json!({"during": "combat"}));
        assert!(choices_printed(line, &other, &whole(line), &BTreeMap::new()).is_err());
        let unprinted = "Your opponents can't cast spells or activate abilities of creatures.";
        assert!(choices_printed(unprinted, &shared, &whole(unprinted), &BTreeMap::new()).is_err());
    }

    /// CR 615.10, 611.3a: a per-event prevention's "if ... would" is its
    /// event, never a stand-in for a dropped "during" or "as long as".
    #[test]
    fn per_event_prevention_credits_only_its_if_would_clause() {
        let prevention = json!({
            "static": "prevent-damage",
            "prevention": {
                "eventScope": {"sources": "each", "recipients": "each"},
                "kind": "all",
                "shield": {"shield": "damage-budget", "amount": {"amount": "fixed", "value": 1}}
            }
        });
        let unguarded = ability(json!({"kind": "static", "effect": prevention}));
        let guarded = ability(json!({"kind": "static", "effect": {"static": "conditional",
            "condition": {"condition": "your-turn"}, "effect": prevention}}));
        let whole = |line: &str| [(vec![String::new()], 0, line.len())];
        let plain = "If a source would deal damage to you, prevent 1 of that damage.";
        let during =
            "During your turn, if a source would deal damage to you, prevent 1 of that damage.";
        let dropped = "During your turn, prevent 1 of the damage a source would deal to you.";
        assert!(choices_printed(plain, &unguarded, &whole(plain), &BTreeMap::new()).is_ok());
        assert!(choices_printed(during, &guarded, &whole(during), &BTreeMap::new()).is_ok());
        // The turn condition is printed but missing from the AST.
        assert!(choices_printed(during, &unguarded, &whole(during), &BTreeMap::new()).is_err());
        // No "if ... would" clause carries the per-event scope.
        assert!(choices_printed(dropped, &unguarded, &whole(dropped), &BTreeMap::new()).is_err());
    }

    #[test]
    fn entry_choice_requires_its_printed_decline_clause() {
        let ability = ability(json!({
            "kind": "static", "effect": {"static": "entry-choice",
                "what":{"ref":"this","noun":"land"}, "who":{"player":"you"},
                "costs":[{"cost":"pay-life","amount":{"amount":"fixed","value":2}}],
                "declined": {"tapped": true}}
        }));
        let prefix = "As this land enters, you may pay 2 life.";
        for (end, valid) in [
            (" If you don't, it enters tapped.", true),
            (" If you do, it enters tapped.", false),
            (" If you don't, it enters untapped.", false),
            ("", false),
        ] {
            let line = format!("{prefix}{end}");
            let spans = [(vec![String::new()], 0, line.len())];
            assert_eq!(
                choices_printed(&line, &ability, &spans, &BTreeMap::new()).is_ok(),
                valid
            );
        }
    }

    #[test]
    fn an_intervening_if_follows_the_certified_event_span_past_its_commas() {
        let line = "Whenever a player casts a white, blue, or black spell, if you control an artifact, draw a card.";
        let segments = [
            span(
                line,
                "/trigger",
                "Whenever a player casts a white, blue, or black spell,",
            ),
            span(
                line,
                "/effects/0",
                "if you control an artifact, draw a card.",
            ),
        ];
        let source = json!({"kind": "triggered", "trigger": {"trigger": "cast",
            "who":{"player":"a-player"},"what":{"cls":"spell"}},
            "effects": [{"steps": [], "condition": {"condition": "your-turn"},
                         "conditionKind": "if"}]});
        let sentence = ability(source.clone());
        let failure = intervening_if(line, &sentence, &segments).unwrap_err();
        assert_eq!(failure.path, "abilities.condition");
        let mut trigger = source;
        trigger["condition"] = json!({"condition": "your-turn"});
        let trigger = ability(trigger);
        let segments = [
            span(
                line,
                "/trigger",
                "Whenever a player casts a white, blue, or black spell,",
            ),
            span(line, "/condition", "if you control an artifact,"),
            span(line, "/effects/0", "draw a card."),
        ];
        assert!(intervening_if(line, &trigger, &segments).is_ok());
        // A condition after the effect is a resolution condition (CR 608.2c).
        let line = "At the beginning of your upkeep, you lose 2 life if you don't control an Ogre.";
        let segments = [
            span(line, "/trigger", "At the beginning of your upkeep,"),
            span(
                line,
                "/effects/0",
                "you lose 2 life if you don't control an Ogre.",
            ),
        ];
        assert!(intervening_if(line, &sentence, &segments).is_ok());
    }

    #[test]
    fn a_keyword_block_is_checked_like_any_other() {
        let line = "Flying if you control an artifact";
        let ability = ability(json!({"kind": "keywords", "keywords": [{"keyword": "flying"}]}));
        let segments = [(vec!["/keywords".to_owned()], 0, line.len())];
        assert!(choices_printed(line, &ability, &segments, &BTreeMap::new()).is_err());
        assert!(
            choices_printed(
                "Flying",
                &ability,
                &[(vec!["/keywords".to_owned()], 0, 6)],
                &BTreeMap::new()
            )
            .is_ok()
        );
    }

    #[test]
    fn a_joint_trigger_header_counts_and_certifies_its_condition() {
        let line = "When this creature enters, if you control an artifact, draw a card.";
        let header = "When this creature enters, if you control an artifact,";
        let segments = [
            (
                vec!["/trigger".to_owned(), "/condition".to_owned()],
                0,
                header.len(),
            ),
            span(line, "/effects/0", "draw a card."),
        ];
        let mut source = json!({"kind": "triggered", "trigger": {"trigger": "enters",
            "what":{"ref":"this","noun":"creature"}},
            "condition": {"condition": "your-turn"}, "effects": [{"steps": []}]});
        let block = ability(source.clone());
        assert!(intervening_if(line, &block, &segments).is_ok());
        assert!(choices_printed(line, &block, &segments, &BTreeMap::new()).is_ok());
        source.as_object_mut().unwrap().remove("condition");
        assert!(intervening_if(line, &ability(source), &segments).is_err());
    }

    #[test]
    fn a_paid_outcome_prints_its_polarity() {
        let you_do = ast::Condition::YouDo(Box::new(ast::ConditionYouDo {}));
        let you_dont = ast::Condition::YouDont(Box::new(ast::ConditionYouDont {}));
        let they_cant = ast::Condition::PrecedingAction(Box::new(ast::ConditionPrecedingAction {
            who: Box::new(ast::PlayerRef::They(Box::new(ast::PlayerRefThey {}))),
            outcome: ast::PlayerFilterPrecedingAction::Unable,
        }));
        for (text, sentence, ok) in [
            ("if you do, you gain 1 life.", &you_do, true),
            ("if the player does, draw a card.", &you_do, true),
            ("if you do, you gain 1 life.", &you_dont, false),
            (
                "if they don't, you create a treasure token.",
                &you_dont,
                true,
            ),
            ("if that player doesn't, draw.", &you_do, false),
            ("if the player does not, draw.", &you_dont, true),
            ("if they can't, you draw a card.", &they_cant, true),
            ("if that player cannot, draw.", &they_cant, true),
            ("if they don't, you draw a card.", &they_cant, false),
        ] {
            assert_eq!(outcome_printed(text, Some(sentence)).is_ok(), ok, "{text}");
        }
    }

    #[test]
    fn segments_scope_each_clause_to_its_own_sentence() {
        let line =
            "Return target creature to its owner's hand. If you control an artifact, draw a card.";
        let first = "Return target creature to its owner's hand.";
        let second = "If you control an artifact, draw a card.";
        let segments = [
            span(line, "/effects/0", first),
            span(line, "/effects/1", second),
        ];
        let condition = json!({"condition":"your-turn"});
        let block = |at: usize| {
            let mut effects = vec![json!({"steps": []}), json!({"steps": []})];
            effects[at]["condition"] = condition.clone();
            effects[at]["conditionKind"] = json!("if");
            ability(json!({"kind": "spell", "effects": effects}))
        };
        assert!(choices_printed(line, &block(1), &segments, &BTreeMap::new()).is_ok());
        // The same block totals, but the condition moved to the sentence
        // that does not print it.
        assert!(choices_printed(line, &block(0), &segments, &BTreeMap::new()).is_err());
    }
}
