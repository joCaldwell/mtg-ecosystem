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
//!   (CR 603.2), `trigger/of/whileTrue`. Elsewhere "while" is no clause.
//! * "unless": a condition of kind `unless`; "if" and "unless" never stand
//!   in for each other.
//! * "up to" (CR 601.2c, 700.2): an `upTo` operand or a chosen count whose
//!   minimum is zero. "For any number of opponents, [act on] target ..." is
//!   an `upTo` target of each opponent, so it counts as one too.
//! * CR 118.12: "If [a player] does" is `you-do`, "If [a player] doesn't" is
//!   `you-dont`.
//!
//! Reminder text and quoted abilities are not the block's own words. Card
//! names and literal operands are the parser's certified AST, not re-read
//! here.
//!
//! Pinned Comprehensive Rules 2026-11-06:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use ast::{PrintedCarrier, PrintedClause};
use resolution::AbilityPaths;

fn disagrees() -> Failure {
    unsupported(
        "compose.effects",
        "printed choice, limit or condition disagrees with the AST",
    )
}

fn granted_permission(effect: &ast::Effect) -> Option<&ast::CardPlayInstruction> {
    match effect {
        ast::Effect::GrantPlayPermission(x) => Some(&x.permission),
        _ => None,
    }
}

fn static_permission(effect: &ast::StaticEffect) -> Option<&ast::CardPlayInstruction> {
    match effect {
        ast::StaticEffect::PlayPermission(x) => Some(&x.permission),
        _ => None,
    }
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

/// CR 603.8: a state trigger prints its condition as its "When" header.
fn state_when(text: &str, state: bool) -> usize {
    usize::from(state && text.trim_start().starts_with("when "))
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
    // replacement to name the tap event directly in its "if" clause, and
    // "causes you to discard" names a discard's.
    let clauses: Vec<Vec<&str>> = text
        .split(['.', ',', ';', ':', '\u{2014}'])
        .map(|clause| {
            clause
                .split(|c: char| !(c.is_alphabetic() || c == '\''))
                .filter(|w| !w.is_empty())
                .collect()
        })
        .collect();
    // CR 614.1a: "if [event] would [happen] while [condition]" and "... and
    // it wasn't [condition]".
    let while_would = clauses
        .iter()
        .filter(|words| {
            let would = words.iter().position(|word| *word == "would");
            would.is_some_and(|at| {
                let event = &words[at..];
                (statics && event.contains(&"while"))
                    || event.windows(3).any(|w| w == ["and", "it", "wasn't"])
            })
        })
        .count();
    let would = clauses
        .iter()
        .map(|words| {
            (0..words.len())
                .filter(|&i| {
                    let event = &words[i + 1..];
                    words[i] == "if"
                        && (event.contains(&"would")
                            || (statics
                                && event
                                    .windows(4)
                                    .any(|w| w == ["causes", "you", "to", "discard"]))
                            || (statics
                                && event.ends_with(&["for", "mana"])
                                && event.iter().any(|word| matches!(*word, "tap" | "tapped"))))
                })
                .count()
        })
        .sum::<usize>();
    // CR 615.8: "the next time [event] would [happen]" prints no "if".
    let next_would = clauses
        .iter()
        .filter(|words| words.starts_with(&["the", "next", "time"]) && words.contains(&"would"))
        .count();
    // CR 608.2d: "any player may have [it] deal N damage to them" is part of
    // the condition "if no one does" (an "unless") or "if a player does".
    let offered = (clauses.iter())
        .filter(|words| {
            words
                .windows(4)
                .any(|w| matches!(w, ["any", _, "may", "have"]))
                && words.ends_with(&["damage", "to", "them"])
        })
        .count();
    let refused = offered.min(phrases(&["if", "no", "one", "does"]));
    // CR 608.2c: "If it doesn't, ..." is the other branch of the test before.
    let denied = (clauses.iter())
        .filter(|words| matches!(words[..], ["if", "it", "doesn't" | "isn't" | "wasn't"]))
        .count();
    let chosen_opponents = phrases(&["for", "any", "number", "of", "opponents"]);
    // CR 609.4b: "If you cast a spell this way, you may spend mana as though
    // ..." names the permission's own spell, not a condition.
    let this_way = |follows: &dyn Fn(&[&str]) -> bool| {
        (clauses.windows(2))
            .filter(|pair| pair[0].join(" ") == "if you cast a spell this way" && follows(&pair[1]))
            .count()
    };
    let spent_this_way = this_way(&|words| words.starts_with(&["you", "may", "spend", "mana"]));
    // CR 118.9, 601.3b: so do "pay life equal to its mana value rather than pay
    // its mana cost" and "you may cast it as though it had flash", which has
    // no other "may" either.
    let paid_this_way =
        this_way(&|words| words.first() == Some(&"pay") && words.contains(&"rather"));
    let timed_this_way =
        this_way(&|words| words.join(" ") == "you may cast it as though it had flash");
    Counts {
        // CR 609.4b: "mana of any type can be spent" permits the same as "you
        // may spend mana as though it were mana of any type".
        may: (words("may") - offered - timed_this_way)
            + phrases(&["mana", "of", "any", "type", "can", "be", "spent"])
            + phrases(&["mana", "of", "any", "color", "can", "be", "spent"]),
        // "if A or if B" is one disjunctive condition (CR 602.5b).
        condition: (words("if") + static_conditions
            // CR 720.3a: "To solve — [condition]" means "if [condition]".
            + usize::from(text.starts_with("to solve \u{2014} "))
            // CR 702.138c: "escapes with" means "if this permanent escaped".
            + phrases(&["escapes", "with"])
            // CR 509.1c: "all creatures able to block it do so" is an "if
            // able" requirement; "attacks or blocks ... if able" is two.
            + phrases(&["able", "to", "block"])
            + phrases(&["attacks", "or", "blocks", "each", "combat", "if", "able"])
            + phrases(&["attacks", "or", "blocks", "this", "turn", "if", "able"]))
        .saturating_sub(would + refused + denied + spent_this_way + paid_this_way + timed_this_way)
        .saturating_sub(phrases(&["or", "if"]))
            + while_would,
        would: would
            + next_would
            // CR 616.1: "double all damage that [sources] would deal".
            + usize::from(text.starts_with("double all damage that ") && text.contains(" would ")),
        unless: words("unless") + refused,
        // CR 107.1: "a number between 0 and 10" prints its minimum.
        limit: phrases(&["up", "to"])
            + chosen_opponents
            + text.matches("number between 0 and ").count(),
        unbounded_targets: phrases(&["any", "number", "of", "target"])
            + phrases(&["any", "number", "of", "targets"]),
        // CR 509.1b: "can block any number of creatures" is a blocking
        // permission, not a choice.
        unbounded_choices: phrases(&["any", "number", "of"])
            + phrases(&["any", "amount", "of", "mana"])
            - phrases(&["any", "number", "of", "target"])
            - phrases(&["any", "number", "of", "targets"])
            - phrases(&["block", "any", "number", "of"])
            - chosen_opponents,
        duration: if statics {
            0
        } else {
            phrases(&["as", "long", "as"])
        },
    }
}

fn conditional_mana_rider(mana: &ast::EffectAddMana) -> bool {
    crate::rules::lower_spend_rule(mana.restriction.as_deref(), mana.riders.as_deref(), None)
        .is_ok_and(|rule| rule.is_some_and(|rule| rule.unlimited()))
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

/// CR 611.3, 601.2i: where "once during each of your turns" limits a static
/// permission or a price it gives.
fn own_turn_cast_limit(ability: &ast::Ability) -> Option<&'static str> {
    let ast::Ability::Static(block) = ability else {
        return None;
    };
    let your_turn = |maximum, during| {
        maximum == 1 && during == ast::CardPlayInstructionUseLimitTurnDuring::Your
    };
    let (effect, grouped) = match &*block.effect {
        // CR 614.1a: "Once during each of your turns, you may cast [a spell].
        // If a spell cast this way would be put into your graveyard, ..."
        ast::StaticEffect::Group(group) => match group.effects.as_slice() {
            [first, ast::StaticEffect::Replacement(_)] => (first, true),
            _ => return None,
        },
        effect => (effect, false),
    };
    match effect {
        ast::StaticEffect::PlayPermission(x) => matches!(x.permission.use_limit.as_deref(),
            Some(ast::CardPlayInstructionUseLimit::Turn(x)) if your_turn(x.maximum, x.during))
        .then_some(if grouped {
            "/effect/effects/0/permission/useLimit"
        } else {
            "/effect/permission/useLimit"
        }),
        _ if grouped => None,
        ast::StaticEffect::AlternativeCost(x) => (x.use_limit.as_deref())
            .is_some_and(|x| your_turn(x.maximum, x.during))
            .then_some("/effect/useLimit"),
        _ => None,
    }
}

/// CR 611.2b: the "for as long as" of a change to characteristics.
fn change_bound(step: &ast::Effect) -> Option<&ast::DurationAsLongAs> {
    let duration = match step {
        ast::Effect::Pump(x) => &x.duration,
        ast::Effect::SetPt(x) => &x.duration,
        ast::Effect::GainAbilities(x) => &x.duration,
        _ => return None,
    };
    match duration.as_deref() {
        Some(ast::Duration::AsLongAs(bound)) => Some(bound),
        _ => None,
    }
}

/// The path of the step printed right before the one at `path`.
fn previous_step(path: &str) -> Option<String> {
    let (steps, index) = path.rsplit_once('/')?;
    let before = index.parse::<usize>().ok()?.checked_sub(1)?;
    Some(format!("{steps}/{before}"))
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
        // The later permissions of a group with one fronted condition.
        let mut fronted: Vec<String> = Vec::new();
        ability.visit_printed(|path, fact| match fact {
            PrintedCarrier::Clause(clause) => clauses.push((path.to_owned(), clause)),
            PrintedCarrier::Number(0) if path.ends_with("/minimum") || path.ends_with("/min") => {
                clauses.push((path.to_owned(), PrintedClause::Limit));
            }
            _ => {}
        });
        // CR 508.1h, 509.1d: the declaration cost reads the payer clause whole.
        for rule in resolution::closed_declaration_costs(ability) {
            clauses.push((format!("{rule}/who"), PrintedClause::Unless));
        }
        // CR 602.5, 605.1a: "can't be activated unless they're mana
        // abilities" is the prohibited abilities' `manaAbility: false`.
        ability.visit_operands(|path, node| {
            // CR 603.2: "attacks or blocks while ..." prints for each of its
            // events the "while" the text says once.
            if let ast::AbilityNode::Trigger(ast::Trigger::AnyOf(_)) = node {
                clauses.retain(|(at, _)| {
                    !(at.strip_prefix(&format!("{path}/events/")))
                        .is_some_and(|at| !at.starts_with("0/") && at.ends_with("/of/whileTrue"))
                });
            }
            // CR 608.2c: "Otherwise" after two choices' sentences prints no
            // condition, so its sentence states one with no kind.
            if let ast::AbilityNode::Sentence(sentence) = node
                && sentence.condition_kind.is_none()
                && (sentence.condition.as_deref()).is_some_and(super::control::reads_choice)
            {
                let condition = format!("{path}/condition");
                clauses.retain(|(at, _)| *at != condition);
            }
            // A paid cost's "choose both instead" or "choose any number
            // instead" has a condition and no permission. The modal lowerer
            // certifies its exact header.
            if let ast::AbilityNode::Effect(ast::Effect::Modal(modal)) = node
                && modal.conditional_count.as_ref().is_some_and(|alternate| {
                    super::modal::mandatory_alternate(&alternate.condition)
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
            // CR 508.1c, 509.1b: "can't attack unless at least two other
            // creatures attack" prints the rule itself as its "unless".
            if let ast::AbilityNode::StaticEffect(ast::StaticEffect::CombatRule(x)) = node
                && let ast::CombatRule::DeclaredWith(_) = &*x.rule
            {
                clauses.push((format!("{path}/rule/minimum"), PrintedClause::Unless));
            }
            // CR 611.2a: a resolving "can't ... during that player's next
            // turn" prints how long it lasts, not a condition.
            if let ast::AbilityNode::Effect(ast::Effect::Prohibit(x)) = node
                && let Some(ast::ProhibitionWindow::NextTurn(_)) =
                    prohibition_window(&x.prohibition)
            {
                let window = format!("{path}/prohibition/when");
                clauses.retain(|(at, clause)| {
                    at != &window || !matches!(clause, PrintedClause::Condition)
                });
            }
            // CR 603.2d: "If [event] causes a triggered ability ... to
            // trigger" prints its cause as the static's "if", and "If a
            // triggered ability ... triggers" the ability.
            if let ast::AbilityNode::StaticEffect(ast::StaticEffect::AdditionalTriggers(x)) = node {
                let clause = if x.cause.is_some() {
                    "cause"
                } else {
                    "abilities"
                };
                clauses.push((format!("{path}/{clause}"), PrintedClause::Condition));
            }
            // CR 508.1a: "if [it] attacked during [a player's] last turn" says
            // when by a second "during", which a static counts with its "if".
            if matches!(ability, ast::Ability::Static(_))
                && let ast::AbilityNode::Condition(ast::Condition::Happened(said)) = node
                && matches!(
                    said.of.during.as_deref(),
                    Some(ast::HappenedPeriod::OwnLastTurn | ast::HappenedPeriod::LastTurnOf(_))
                )
            {
                clauses.push((format!("{path}/of/during"), PrintedClause::Condition));
            }
            // CR 601.3: "only during [a turn or its steps]" prints one
            // "during"; "before" and "after" print none.
            if let ast::AbilityNode::StaticEffect(ast::StaticEffect::CastRestriction(x)) = node {
                for (i, window) in x.windows.iter().flatten().enumerate() {
                    if window.turn.is_some() || window.during.is_some() {
                        clauses.push((format!("{path}/windows/{i}"), PrintedClause::Condition));
                    }
                }
            }
            // CR 502.3: "doesn't untap during [its controller's] untap step"
            // prints the step the rule changes as its "during".
            if let ast::AbilityNode::StaticEffect(
                ast::StaticEffect::UntapStepSuppression(_)
                | ast::StaticEffect::UntapDuringStep(_)
                | ast::StaticEffect::OptionalUntap(_),
            ) = node
            {
                clauses.push((format!("{path}/step"), PrintedClause::Condition));
            }
            // CR 502.3: "can't untap more than N ... during their untap
            // steps" prints the step it limits as its "during".
            if let ast::AbilityNode::StaticEffect(ast::StaticEffect::UntapStepLimit(_)) = node {
                clauses.push((format!("{path}/who"), PrintedClause::Condition));
            }
            // CR 502.3: "you may choose not to untap" prints that choice.
            if let ast::AbilityNode::StaticEffect(ast::StaticEffect::OptionalUntap(_)) = node {
                clauses.push((format!("{path}/who"), PrintedClause::May));
            }
            // CR 118.9, 601.2b: "you may [cost] rather than pay this spell's
            // mana cost" prints the caster's choice of the alternative cost.
            if let ast::AbilityNode::StaticEffect(ast::StaticEffect::AlternativeCost(_)) = node {
                clauses.push((format!("{path}/static"), PrintedClause::May));
            }
            // CR 508.1g: "you may exert this creature as it attacks" prints
            // the attacking player's choice of the cost.
            if let ast::AbilityNode::Ability(ast::Ability::ExertOnAttack(_)) = node {
                clauses.push((format!("{path}/what"), PrintedClause::May));
            }
            // CR 707.5, 614.1c: "you may have this [permanent] enter as a
            // copy" prints the controller's choice to copy.
            if let ast::AbilityNode::StaticEffect(ast::StaticEffect::EntryCopy(copy)) = node
                && copy.optional.is_some()
            {
                clauses.push((format!("{path}/static"), PrintedClause::May));
            }
            // CR 614.1a: "you may [Y] instead" prints the choice to apply
            // the replacement.
            if let ast::AbilityNode::StaticEffect(ast::StaticEffect::Replacement(x)) = node
                && x.replacement.optional.is_some()
            {
                clauses.push((format!("{path}/replacement/optional"), PrintedClause::May));
            }
            // CR 609.4b: "you may spend mana as though ...".
            if let ast::AbilityNode::StaticEffect(ast::StaticEffect::ManaSpending(_)) = node {
                clauses.push((path.to_string(), PrintedClause::May));
            }
            // CR 103.6b: "You may reveal this card from your opening hand.
            // If you do, ..." prints the action's choice and its "if you do".
            if let ast::AbilityNode::StaticEffect(ast::StaticEffect::Reveal(_)) = node {
                clauses.push((format!("{path}/static"), PrintedClause::May));
                clauses.push((format!("{path}/effects"), PrintedClause::Condition));
            }
            // CR 609.4b: the permission's mana spending prints its own "may".
            let permission = match node {
                ast::AbilityNode::Effect(x) => granted_permission(x),
                ast::AbilityNode::StaticEffect(x) => static_permission(x),
                _ => None,
            };
            // "During your turn, if [condition]" prints both.
            if let Some(ast::CardPlayInstruction {
                condition: Some(condition),
                ..
            }) = permission
                && let ast::Condition::Conditions(all) = &**condition
                && all.condition == ast::ConditionConditionsCondition::AllOf
                && let [ast::Condition::Turn(_), _] = all.conditions.as_slice()
            {
                let turn = format!("{path}/permission/condition/conditions/0");
                clauses.push((turn, PrintedClause::Condition));
            }
            // CR 406.3: "you may look at and play that card for as long as
            // it remains exiled" prints one "may" and one duration.
            if let ast::AbilityNode::Effect(ast::Effect::Simultaneous(group)) = node
                && let [
                    ast::Effect::GrantLookPermission(_),
                    ast::Effect::GrantPlayPermission(_),
                ] = group.steps.as_slice()
            {
                let look = format!("{path}/steps/0");
                clauses.retain(|(at, _)| !contains_path(&look, at));
            }
            // CR 601.3b: "the next [spell] you cast this turn can be cast as
            // though it had flash" prints no "may".
            if permission.is_some_and(|permission| permission.occurrence.is_some()) {
                let printed = format!("{path}/permission");
                clauses
                    .retain(|(at, clause)| !matches!(clause, PrintedClause::May) || *at != printed);
            }
            // CR 611.2b: "during any turn you attacked, you may play that
            // card" prints its condition with no "if".
            if let ast::AbilityNode::Effect(ast::Effect::GrantPlayPermission(granted)) = node
                && let ast::EffectGrantPlayPermissionDuration::RestOfGame(_) = &*granted.duration
            {
                let during = format!("{path}/permission/condition");
                clauses.retain(|(at, clause)| {
                    !matches!(clause, PrintedClause::Condition) || *at != during
                });
            }
            // CR 601.3b: "as though it had flash if you pay {2} more to cast
            // it" prints the price as an "if"; other costs print "by".
            if let ast::AbilityNode::StaticEffect(_) = node
                && let Some(costs) = permission.and_then(|x| x.additional_costs.as_deref())
                && matches!(costs, [ast::Cost::Mana(_)])
            {
                let price = format!("{path}/permission/additionalCosts");
                clauses.push((price, PrintedClause::Condition));
            }
            // CR 614.1c: "If you do, it enters with ...", "If you cast a
            // spell this way, it gains ..." print each rider's own "if".
            let riders = permission.and_then(|x| x.riders.as_deref());
            for (i, rider) in riders.unwrap_or_default().iter().enumerate() {
                if let ast::PlayRider::Entry(_) | ast::PlayRider::GainAbilities(_) = rider {
                    let rider = format!("{path}/permission/riders/{i}");
                    clauses.push((rider, PrintedClause::Condition));
                }
            }
            // "You may cast it, and mana of any type can be spent to cast that
            // spell", while the step resolves.
            if let ast::AbilityNode::Effect(ast::Effect::PlayCard(play)) = node
                && play.instruction.mana_payment.is_some()
            {
                let payment = format!("{path}/instruction/manaPayment");
                clauses.push((payment, PrintedClause::May));
            }
            if permission.is_some_and(|permission| permission.mana_payment.is_some()) {
                let payment = format!("{path}/permission/manaPayment");
                clauses.push((payment, PrintedClause::May));
            }
            // A fronted "may" applies to the whole group of permissions for
            // one player from one zone. Keep all other clauses.
            let (at, group): (_, Vec<_>) = match node {
                ast::AbilityNode::StaticEffect(ast::StaticEffect::Group(group)) => (
                    "effects",
                    (group.effects.iter()).map(static_permission).collect(),
                ),
                ast::AbilityNode::Effect(ast::Effect::Simultaneous(group)) => (
                    "steps",
                    (group.steps.iter()).map(granted_permission).collect(),
                ),
                _ => ("", vec![]),
            };
            if let [Some(first), rest @ ..] = group.as_slice()
                && rest
                    .iter()
                    .all(|x| x.is_some_and(|x| x.who == first.who && x.from == first.from))
            {
                let repeated: Vec<_> = (1..group.len())
                    .map(|i| format!("{path}/{at}/{i}/permission"))
                    .collect();
                clauses.retain(|(at, clause)| {
                    !matches!(clause, PrintedClause::May) || !repeated.contains(at)
                });
                // "During each of your turns, you may play a land and cast a
                // spell ...": so does the group's one fronted condition.
                if first.condition.is_some()
                    && rest
                        .iter()
                        .all(|x| x.is_some_and(|x| x.condition == first.condition))
                {
                    fronted.extend(repeated.iter().map(|x| format!("{x}/condition")));
                }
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
            // CR 608.2d: "If two or more are tied, you choose one of them."
            if let ast::AbilityNode::Effect(effect) = node
                && crate::rules::tied_operand(effect).is_some()
            {
                clauses.push((path.to_string(), PrintedClause::Condition));
            }
            if let ast::AbilityNode::StaticEffect(ast::StaticEffect::CostModification(x)) = node
                && let ast::CostModificationScope::Activate(scope) = &*x.scope
                && let Some(ast::ObjectRef::Each(each)) = scope.abilities.as_deref()
                && each.filter.mana_ability == Some(false)
            {
                clauses.push((
                    format!("{path}/scope/abilities/filter/manaAbility"),
                    PrintedClause::Unless,
                ));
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
        if let Some(path) = own_turn_cast_limit(ability) {
            clauses.push((path.to_owned(), PrintedClause::Condition));
        }
        let mut unbounded = BTreeSet::new();
        let mut unbounded_choices = BTreeSet::new();
        let mut announced = BTreeSet::new();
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
                ast::AbilityNode::Object(ast::ObjectRef::FromPool(some))
                    if some.up_to.is_none()
                        && matches!(&*some.count, ast::Amount::Chosen(count)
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
                // CR 107.3f: a cost paid "any number of times" or "up to
                // three times" as the step resolves.
                ast::AbilityNode::Effect(ast::Effect::PayCost(pay)) => match pay.times.as_deref() {
                    Some(ast::EffectPayCostTimes::AnyNumber) => {
                        unbounded_choices.insert(format!("{path}/times"));
                    }
                    Some(ast::EffectPayCostTimes::UpTo(_)) => {
                        clauses.push((format!("{path}/times"), PrintedClause::Limit));
                    }
                    None => {}
                },
                // CR 107.3f: "any amount of mana" paid as the step resolves.
                ast::AbilityNode::Cost(ast::Cost::ManaAmount(mana))
                    if matches!(&*mana.amount, ast::Amount::Chosen(chosen)
                        if chosen.minimum == 0 && chosen.maximum.is_none()) =>
                {
                    unbounded_choices.insert(format!("{path}/amount"));
                }
                // CR 122.5, 608.2d: "move any number of counters" chosen
                // while the step resolves.
                ast::AbilityNode::Effect(ast::Effect::MoveCounters(moved))
                    if matches!(moved.count.as_ref(),
                        ast::CostRemoveCountersCount::Amount(count)
                        if matches!(count.as_ref(), ast::Amount::Chosen(chosen)
                            if chosen.minimum == 0 && chosen.maximum.is_none())) =>
                {
                    unbounded_choices.insert(format!("{path}/count"));
                }
                // CR 115.3: "any number of target creatures each get +1/+1
                // and gain flying" prints one use of "target"; the parser
                // repeats it on each of the changes.
                ast::AbilityNode::Object(ast::ObjectRef::Target(target))
                    if target
                        .selection_id
                        .as_ref()
                        .is_some_and(|id| !announced.insert(id.as_str())) =>
                {
                    clauses.retain(|(at, _)| !contains_path(path, at));
                }
                // CR 614.15: "those permanents and/or players" are the
                // original's targets named again, their number with them.
                ast::AbilityNode::Object(ast::ObjectRef::AnyTarget(_))
                    if path.rsplit_once("/instead/").is_some_and(|(at, _)| {
                        matches!(paths.effect(at), Some(ast::Effect::SelfReplacement(step))
                            if step.target_policy
                                == ast::EffectSelfReplacementTargetPolicy::RetainOriginal)
                    }) =>
                {
                    clauses.retain(|(at, _)| !contains_path(path, at));
                }
                ast::AbilityNode::Object(ast::ObjectRef::AnyTarget(target)) => {
                    if matches!(target.count.as_deref(), Some(ast::Amount::Chosen(count))
                        if count.minimum == 0 && count.maximum.is_none())
                    {
                        unbounded.insert(format!("{path}/count"));
                    }
                }
                ast::AbilityNode::Player(
                    ast::PlayerRef::TargetPlayer(_) | ast::PlayerRef::TargetOpponent(_),
                ) if let Some(id) = paths.selection_id(path)
                    && !announced.insert(id) =>
                {
                    clauses.retain(|(at, _)| !contains_path(path, at));
                }
                ast::AbilityNode::Player(who) => {
                    let count = match who {
                        ast::PlayerRef::TargetPlayer(target) => target.count.as_deref(),
                        ast::PlayerRef::TargetOpponent(target) => target.count.as_deref(),
                        _ => None,
                    };
                    if matches!(count, Some(ast::Amount::Chosen(count))
                        if count.minimum == 0 && count.maximum.is_none())
                    {
                        unbounded.insert(format!("{path}/count"));
                    }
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
                // "gets +2/+2 and has fear for as long as [...]" prints one
                // bound; the parser repeats it on each of the changes.
                ast::AbilityNode::Effect(effect)
                    if change_bound(effect).is_some()
                        && previous_step(path).and_then(|at| change_bound(paths.effect(&at)?))
                            == change_bound(effect) =>
                {
                    let repeated = format!("{path}/duration");
                    clauses.retain(|(at, clause)| {
                        !matches!(clause, PrintedClause::Duration) || !contains_path(&repeated, at)
                    });
                }
                ast::AbilityNode::Effect(ast::Effect::AddMana(mana))
                    if conditional_mana_rider(mana) =>
                {
                    // CR 106.6: the rider's if belongs to the spend.
                    let said = match mana.riders.as_deref() {
                        Some([ast::ManaSpendingRider::Effect(_)]) => "riders/0/effects/0",
                        _ => "riders",
                    };
                    clauses.push((format!("{path}/{said}"), PrintedClause::Condition));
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
                // CR 611.2b: "[they] can't attack you for as long as [...]"
                // with no other duration: the archive folds its bound into
                // the rule's condition.
                ast::AbilityNode::Effect(ast::Effect::CombatRule(step))
                    if step.duration.is_none()
                        && matches!(&*step.rule, ast::CombatRule::AttackRestriction(_)) =>
                {
                    let bound = format!("{path}/rule/conditionKind");
                    for (at, clause) in &mut clauses {
                        if *at == bound && matches!(clause, PrintedClause::Condition) {
                            *clause = PrintedClause::Duration;
                        }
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
        clauses.retain(|(at, clause)| {
            !matches!(clause, PrintedClause::Condition)
                || !fronted.iter().any(|x| contains_path(x, at))
        });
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
        let own = |path: &str| {
            self.counts(field, path) && !separate.iter().any(|s| contains_path(s, path))
        };
        found.unbounded_targets += self.unbounded.iter().filter(|p| own(p)).count();
        found.unbounded_choices += self.unbounded_choices.iter().filter(|p| own(p)).count();
        for (path, clause) in &self.clauses {
            if !own(path) {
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
    use ast::ConditionPrecedingActionOutcome as O;
    let Some((_, outcome)) = condition.and_then(super::control::decision_read) else {
        return Ok(());
    };
    let clause = text
        .trim_start()
        .strip_prefix("if ")
        .and_then(|rest| rest.split_once(','))
        .map(|(clause, _)| clause.trim_end());
    // "If you don't cast it this way,": the verb is printed again.
    if let (Some(ast::Condition::NotCast(_)), Some(clause)) = (condition, clause) {
        return match clause.starts_with("you don't cast ") {
            true => Ok(()),
            false => Err(disagrees()),
        };
    }
    let negative = |c: &str| {
        ["don't", "doesn't", "do not", "does not"]
            .iter()
            .any(|n| c.ends_with(n))
    };
    let positive = |c: &str| [" do", " does", "you pay"].iter().any(|n| c.ends_with(n));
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

/// CR 702.1c: the sentences that "The same is true for [list]" repeats. Each
/// says what the sentence before the list does, with only the keyword its own
/// list item prints put in its place, so the words of that sentence print the
/// tests of them all.
fn repeats(
    line: &str,
    paths: &AbilityPaths<'_>,
    segments: &[(Vec<String>, usize, usize)],
) -> Result<Vec<String>, Failure> {
    /// The sentence with `keyword` written as another.
    fn put(value: &mut serde_json::Value, keyword: &str, with: &str) {
        match value {
            serde_json::Value::String(name) if name == keyword => *name = with.to_owned(),
            serde_json::Value::Array(items) => items.iter_mut().for_each(|v| put(v, keyword, with)),
            serde_json::Value::Object(fields) => {
                fields.remove("variantsAmong");
                fields.values_mut().for_each(|v| put(v, keyword, with));
            }
            _ => {}
        }
    }
    const OPENING: &str = "the same is true for ";
    let mut found = vec![];
    let mut template = None;
    for (index, (fields, start, end)) in segments.iter().enumerate() {
        let text = rules_text(line.get(*start..*end).unwrap_or_default());
        let text = text.trim();
        if let Some(item) = text.strip_prefix(OPENING) {
            template = index
                .checked_sub(1)
                .and_then(|at| segments[at].0.first())
                .and_then(|field| paths.sentence(field))
                .filter(|_| !item.is_empty());
        }
        let (Some(template), [field]) = (template, fields.as_slice()) else {
            continue;
        };
        let item = text.strip_prefix(OPENING).unwrap_or(text);
        let item = item.trim_matches([',', '.', ' ']);
        let item = item.strip_prefix("and ").unwrap_or(item).trim();
        let value = |sentence| serde_json::to_value(sentence).map_err(|_| disagrees());
        let (first, repeated) = (
            value(template)?,
            value(paths.sentence(field).ok_or_else(disagrees)?)?,
        );
        let keyword = granted_keyword(template).ok_or_else(disagrees)?;
        let (mut first, mut repeated) = (first, repeated);
        put(&mut first, keyword, item);
        put(&mut repeated, "", "");
        if first != repeated {
            return Err(disagrees());
        }
        found.push(field.clone());
        if text.ends_with('.') {
            break;
        }
    }
    Ok(found)
}

/// The keyword a sentence's one grant gives.
fn granted_keyword(sentence: &ast::Sentence) -> Option<&str> {
    let [ast::Effect::GainAbilities(gain)] = sentence.steps.as_slice() else {
        return None;
    };
    match gain.abilities.as_slice() {
        [ast::GainedAbility::Keyword(grant)] => Some(&grant.keyword.keyword),
        _ => None,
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
    let repeats = repeats(line, &paths, segments)?;
    let repeated: Vec<&str> = repeats.iter().map(String::as_str).collect();
    carriers.add("", &repeated, &mut found);
    let text = rules_text(line);
    entry_decline_printed(&text, ability)?;
    if own_turn_cast_limit(ability).is_some()
        && !["cast ", "pay ", "play "].iter().any(|what| {
            text.strip_prefix("once during each of your turns, you may ")
                .is_some_and(|rest| rest.starts_with(what))
        })
    {
        return Err(disagrees());
    }
    let event_span = |fields: &[String]| {
        fields
            .iter()
            .any(|field| field == "/trigger" || field.starts_with("/trigger/"))
    };
    let state = matches!(ability, ast::Ability::Triggered(block)
        if matches!(*block.trigger, ast::Trigger::State(_)));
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
            let piece = rules_text(piece);
            expected.condition += event_whiles(&piece) + state_when(&piece, state);
        }
    }
    if expected != found {
        return Err(disagrees());
    }
    for (index, (fields, ..)) in segments.iter().enumerate() {
        // A segment naming the whole block is the whole-block check above.
        if fields.iter().any(String::is_empty)
            || fields.iter().any(|field| repeats.contains(field))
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
                let original = format!("{field}/original");
                let mut nested: Vec<&str> = segments
                    .iter()
                    .flat_map(|(fields, ..)| fields)
                    .map(String::as_str)
                    .filter(|other| *other != field && contains_path(field, other))
                    .collect();
                // The "instead" clause doesn't print the original sentence.
                if matches!(paths.effect(field), Some(ast::Effect::SelfReplacement(_)))
                    && field.strip_suffix("/steps/0").is_some_and(names)
                {
                    nested.push(&original);
                }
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
            expected.condition += event_whiles(&text) + state_when(&text, state);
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
