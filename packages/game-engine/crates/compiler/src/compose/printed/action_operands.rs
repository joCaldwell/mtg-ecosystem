//! Printed operands of draw, mill, discard and life changes.
//!
//! CR 107.1, 109.5, 608.2c: bind a printed recipient and literal count to
//! its own action. A certificate assigns a sentence or modal clause to
//! typed fields. Each action consumes its own verb and following count
//! within that range. A coordinated action can reuse a proved subject.
//! Computed operands still use the account's reference proof and their
//! verb's typed amount lowering.
//!
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt

use super::{ast, contains_path, rules_text};
use crate::{
    compose::block_account::clauses,
    resolution::{BlockResolutionSpans, SpanSegment},
    rules::{
        card_result::{PlayerResultRead, player_result_read},
        each_other_player,
    },
};
use std::collections::BTreeMap;

#[derive(Clone, Copy)]
enum ActionVerb {
    Draw,
    Mill,
    Discard,
    Gain,
    Lose,
}

impl ActionVerb {
    fn verb(self) -> (&'static str, &'static str) {
        match self {
            Self::Draw => ("draw", "draws"),
            Self::Mill => ("mill", "mills"),
            Self::Discard => ("discard", "discards"),
            Self::Gain => ("gain", "gains"),
            Self::Lose => ("lose", "loses"),
        }
    }

    fn noun(self, singular: bool) -> &'static str {
        match self {
            Self::Gain | Self::Lose => "life",
            _ if singular => "card",
            _ => "cards",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Quantity<'a> {
    Fixed(i64),
    X,
    TwiceX,
    Hand,
    PerCounter(i64, &'a str),
    /// CR 701.38a: "[N] for each <word> vote".
    PerVote(i64, &'a str),
    /// CR 105.1, 205.2a: "[N] for each <characteristic> among <set>", with
    /// the characteristic's archived spelling.
    PerDistinct(i64, &'static str),
    /// "[N] for each <what the typed lowerer counts>".
    PerEach(i64),
    Expression,
}

impl<'a> From<&'a ast::Amount> for Quantity<'a> {
    fn from(amount: &'a ast::Amount) -> Self {
        use ast::Amount::*;
        match amount {
            Fixed(number) => Self::Fixed(number.value),
            X(_) => Self::X,
            Twice(twice) if matches!(twice.of.as_ref(), X(_)) => Self::TwiceX,
            Product(product) => match product.factors.as_slice() {
                [Fixed(factor), CounterCount(amount)] => match &*amount.counter {
                    ast::ObjectFilterCounterConstraintsItemCounter::CounterSpec(counter) => {
                        Self::PerCounter(factor.value, &counter.r#type)
                    }
                    _ => Self::PerEach(factor.value),
                },
                [Fixed(factor), VoteCount(count)] => Self::PerVote(factor.value, &count.choice),
                [Fixed(factor), DistinctCount(count)] => {
                    Self::PerDistinct(factor.value, count.characteristic.as_str())
                }
                // "Two times X", "three times X".
                [Fixed(_), X(_)] => Self::Expression,
                [Fixed(factor), _] => Self::PerEach(factor.value),
                _ => Self::Expression,
            },
            _ => Self::Expression,
        }
    }
}

#[derive(Clone, Copy)]
struct Action<'a> {
    verb: ActionVerb,
    who: &'a ast::PlayerRef,
    quantity: Quantity<'a>,
    up_to: bool,
    random: bool,
    for_each: Option<&'a ast::ObjectFilter>,
}

impl<'a> Action<'a> {
    fn of(effect: &'a ast::Effect) -> Option<Self> {
        let (verb, who, quantity, for_each) = match effect {
            ast::Effect::Draw(step) => (
                ActionVerb::Draw,
                &step.who,
                Quantity::from(&*step.amount),
                &step.for_each,
            ),
            ast::Effect::Mill(step) => (
                ActionVerb::Mill,
                &step.who,
                Quantity::from(&*step.amount),
                &step.for_each,
            ),
            ast::Effect::Variant98(step) => {
                let verb = match step.effect {
                    ast::ReplacementEventVariant4Event::GainLife => ActionVerb::Gain,
                    ast::ReplacementEventVariant4Event::LoseLife => ActionVerb::Lose,
                };
                (
                    verb,
                    &step.who,
                    Quantity::from(&*step.amount),
                    &step.for_each,
                )
            }
            ast::Effect::Discard(step) => {
                let quantity = match &*step.what {
                    ast::CostDiscardWhat::Hand => Quantity::Hand,
                    ast::CostDiscardWhat::ObjectRef(cards) => match &**cards {
                        ast::ObjectRef::All(_) => Quantity::Hand,
                        ast::ObjectRef::Filter(cards) => Quantity::from(&*cards.count),
                        // Other discard selections are rejected in discard::lower.
                        _ => return None,
                    },
                };
                (ActionVerb::Discard, &step.who, quantity, &step.for_each)
            }
            _ => return None,
        };
        Some(Self {
            verb,
            who,
            quantity,
            up_to: matches!(effect, ast::Effect::Discard(step)
                if matches!(&*step.what, ast::CostDiscardWhat::ObjectRef(cards)
                    if matches!(&**cards, ast::ObjectRef::Filter(cards) if cards.up_to == Some(true)))),
            random: matches!(effect, ast::Effect::Discard(step) if step.random == Some(true)),
            for_each: for_each.as_deref(),
        })
    }
}

fn number(word: &str) -> Option<i64> {
    const NUMBERS: [&str; 21] = [
        "zero",
        "one",
        "two",
        "three",
        "four",
        "five",
        "six",
        "seven",
        "eight",
        "nine",
        "ten",
        "eleven",
        "twelve",
        "thirteen",
        "fourteen",
        "fifteen",
        "sixteen",
        "seventeen",
        "eighteen",
        "nineteen",
        "twenty",
    ];
    match word {
        "a" | "an" => Some(1),
        "fifty" => Some(50),
        word => word.parse().ok().or_else(|| {
            NUMBERS
                .iter()
                .position(|spelling| *spelling == word)
                .map(|n| n as i64)
        }),
    }
}

fn words(text: &str) -> Vec<&str> {
    let mut words = Vec::new();
    for clause in text.split_inclusive([',', '.', ';', ':']) {
        let (text, punctuation) = if clause.ends_with([',', '.', ';', ':']) {
            clause.split_at(clause.len() - 1)
        } else {
            (clause, "")
        };
        words.extend(
            text.split(|c: char| !c.is_alphanumeric() && !matches!(c, '\'' | '-' | '+' | '/'))
                .filter(|word| !word.is_empty()),
        );
        if !punctuation.is_empty() {
            words.push(punctuation);
        }
    }
    words
}

fn explicit_recipient(who: &ast::PlayerRef, head: &[&str]) -> bool {
    use ast::PlayerRef::*;
    let phrase: &[&str] = match who {
        You(_) => &["you"],
        EachPlayer(_) => &["each", "player"],
        EachOpponent(_) => {
            return matches!(
                head,
                ["each", "opponent"] | ["each", "of", "your", "opponents"]
            );
        }
        // CR 102.3: "each of that player's opponents", by the printed
        // possessive of the one player they oppose.
        EachOpponentOf(player) => {
            let ["each", "of", inner @ .., last, "opponents"] = head else {
                return false;
            };
            return last
                .strip_suffix("'s")
                .is_some_and(|last| explicit_recipient(&player.of, &[inner, &[last]].concat()));
        }
        TargetPlayer(player) => {
            return target_recipient(head, player.count.as_deref(), "player", "players");
        }
        TargetOpponent(player) => {
            return target_recipient(head, player.count.as_deref(), "opponent", "opponents");
        }
        Group(group) if crate::rules::listed_player_group(group) => {
            let [first, second] = group.members.as_slice() else {
                return false;
            };
            let Some(head) = head.strip_suffix(&["each"]) else {
                return false;
            };
            let Some(and) = head.iter().position(|word| *word == "and") else {
                return false;
            };
            return explicit_recipient(first, &head[..and])
                && explicit_recipient(second, &head[and + 1..]);
        }
        // CR 102.2-102.3: an opponent named again is "that opponent".
        ThatPlayer(_) => return matches!(head, ["that", "player" | "opponent"]),
        AttackingPlayer(_) => return matches!(head, ["that" | "the", "attacking", "player"]),
        They(_) => &["they"],
        // CR 614.1a: the player whose event the ability replaces.
        ReplacementEventPlayer(_) => return matches!(head, ["that", "player"] | ["they"]),
        DefendingPlayer(_) => &["defending", "player"],
        ChosenPlayer(_) => &["the", "chosen", "player"],
        Controller(player) => return related_recipient(head, "controller", &player.of),
        Owner(player) => return related_recipient(head, "owner", &player.of),
        // CR 115.4: the one target, named as a player and as a permanent.
        ThatPlayerOrController(either) => {
            let (["that", "player", "or", related @ ..] | [related @ .., "or", "that", "player"]) =
                head
            else {
                return false;
            };
            return related_recipient(related, "controller", &either.of);
        }
        // CR 608.2c, 609.3: this subject qualifies its printed group by
        // inability. The account separately proves the producing action.
        Filtered(filtered) if player_result_read(filtered) == Some(PlayerResultRead::Unable) => {
            return head
                .strip_suffix(&["who", "can't"])
                .is_some_and(|group| explicit_recipient(&filtered.base, group));
        }
        _ if each_other_player(who) => &["each", "other", "player"],
        Filtered(each) if let Some(word) = each.filter.friend_or_foe => {
            return head == ["each", word.as_str()];
        }
        Filtered(group)
            if group.random.is_none()
                && crate::operands::player_filter_fields(&group.filter) == ["attackingPlayer"] =>
        {
            let ["each", _, "attacking", target @ ..] = head else {
                return false;
            };
            return explicit_recipient(&group.base, &head[..2])
                && group
                    .filter
                    .attacking_player
                    .as_deref()
                    .is_some_and(|p| explicit_recipient(p, target));
        }
        Filtered(group) if group.random.is_none() => {
            let ["each", _, "who", clause @ ..] = head else {
                return false;
            };
            return explicit_recipient(&group.base, &head[..2])
                && printed_player_test(&group.filter, clause);
        }
        _ => return false,
    };
    head == phrase
}

// CR 608.2h: the qualifier belongs to this subject. Match the typed
// comparison, including its bound, before consuming the action's count.
fn printed_player_test(filter: &ast::PlayerFilter, clause: &[&str]) -> bool {
    let at_least = |test: &ast::Comparison, n: &str| {
        test.op == ast::ComparisonOp::Ge
            && matches!(&*test.value, ast::Amount::Fixed(fixed) if number(n) == Some(fixed.value))
    };
    match (
        crate::operands::player_filter_fields(filter).as_slice(),
        clause,
    ) {
        (["counterConstraints"], ["has", n, "or", "more", kind, "counters"]) => {
            matches!(filter.counter_constraints.as_deref(), Some([constraint])
                if matches!(&*constraint.counter,
                    ast::ObjectFilterCounterConstraintsItemCounter::CounterSpec(spec) if spec.r#type == *kind)
                && at_least(&constraint.comparison, n))
        }
        (["controls"], ["controls", article @ ("a" | "an"), subject @ ..]) => {
            let controls = filter.controls.as_ref().expect("present field");
            let object = &controls.filter;
            if !at_least(&controls.comparison, article) {
                return false;
            }
            match (crate::operands::present_fields(object).as_slice(), subject) {
                (["cls", "name"], ["permanent", "named", name @ ..]) => {
                    object.cls == Some(ast::ObjectFilterCls::Permanent)
                        && object
                            .name
                            .as_ref()
                            .is_some_and(|printed| words(&rules_text(&printed.value)) == name)
                }
                (["types", "properties"], [kind, "with", property, n, "or", "greater"]) => {
                    matches!(object.types.as_deref(), Some([t]) if t == kind)
                        && matches!(object.properties.as_deref(), Some([test])
                        if test.property.as_str() == *property && at_least(&test.comparison, n))
                }
                _ => false,
            }
        }
        _ => false,
    }
}

fn target_recipient(
    head: &[&str],
    count: Option<&ast::Amount>,
    singular: &str,
    plural: &str,
) -> bool {
    match (head, count) {
        (["target", noun], None) => *noun == singular,
        (["target", noun], Some(ast::Amount::Fixed(count))) => {
            *noun == singular && count.value == 1
        }
        ([word, "target", noun], Some(ast::Amount::Fixed(count))) => {
            *noun == plural && count.value > 1 && number(word) == Some(count.value)
        }
        _ => false,
    }
}

fn related_recipient(head: &[&str], role: &str, of: &ast::ObjectRef) -> bool {
    match (head, of) {
        (["its", actual], ast::ObjectRef::It(_)) => *actual == role,
        // CR 615.5: the source of the damage a prevention applied to.
        (["that" | "the", "source's", actual], ast::ObjectRef::PreventionEventObject(object)) => {
            *actual == role && object.role == ast::ObjectRefPreventionEventObjectRole::Source
        }
        (["that", noun, actual], ast::ObjectRef::That(object))
            if *actual == role && object.plural.is_none() =>
        {
            match object.filter.types.as_deref() {
                None => matches!(
                    (*noun, &object.filter.cls),
                    ("source's", Some(ast::ObjectFilterCls::Source))
                        | ("permanent's", Some(ast::ObjectFilterCls::Permanent))
                ),
                Some([kind]) => noun.strip_suffix("'s") == Some(kind.as_str()),
                _ => false,
            }
        }
        // CR 115.1, 608.2c: "the owner of target ..." names one player by
        // the announced object. Only one plain noun phrase may stand between
        // the target and the predicate it governs.
        (["the", actual, "of", "target", noun @ ..], ast::ObjectRef::Target(target)) => {
            *actual == role
                && matches!(&*target.count, ast::Amount::Fixed(count) if count.value == 1)
                && !noun.is_empty()
                && !noun
                    .iter()
                    .any(|word| matches!(*word, "," | "and" | "or" | "and/or" | "then" | "target"))
        }
        _ => false,
    }
}

fn conjunction(head: &[&str]) -> bool {
    matches!(
        head,
        [] | [","]
            | ["then"]
            | ["and"]
            | [",", "then"]
            | ["and", "then"]
            | [",", "and"]
            | [",", "and", "then"]
    )
}

fn instruction_start(words: &[&str]) -> usize {
    let lead = match words {
        ["then", ",", ..] => 2,
        ["then", ..] => 1,
        _ => 0,
    };
    // A certified sentence or nested instruction can begin with its own
    // condition, quantifier, delayed trigger or replaced event, itself after
    // a duration.
    let lead = match &words[lead..] {
        ["until", "end", "of", "turn", ",", "if", ..] => lead + 5,
        _ => lead,
    };
    if matches!(
        &words[lead..],
        [
            "if" | "unless" | "for" | "at" | "when" | "whenever" | "otherwise",
            ..
        ] | ["the", "next", "time", ..]
    ) {
        let start = words[lead..]
            .iter()
            .position(|word| *word == ",")
            .map_or(lead, |at| lead + at + 1);
        // CR 614.15: a self-replacement's "instead" announces the
        // alternative and governs no recipient or count.
        start + usize::from(words.get(start) == Some(&"instead"))
    } else {
        lead
    }
}

fn printed_quantity(action: &Action<'_>, tail: &[&str]) -> (Quantity<'static>, usize) {
    let verb = action.verb;
    if matches!(verb, ActionVerb::Discard) {
        let controller = matches!(action.who, ast::PlayerRef::You(_));
        // "Discard your hand" or "discard all the cards in your hand".
        let (lead, tail) = match tail {
            ["all", "the", "cards", "in", rest @ ..] => (4, rest),
            _ => (0, tail),
        };
        let hand = if controller {
            matches!(tail, ["your", "hand", ..])
        } else {
            matches!(tail, ["their", "hand" | "hands", ..])
        };
        if hand {
            return (Quantity::Hand, lead + 2);
        }
        // "All nonland cards": the filter's own spans prove which.
        if let ["all", rest @ ..] = tail
            && let Some(noun) = rest.iter().position(|word| *word == "cards")
            && !rest[..noun]
                .iter()
                .any(|word| matches!(*word, "," | "." | ";" | ":"))
        {
            return (Quantity::Hand, noun + 2);
        }
    }
    if let ["twice", "x", noun, ..] = tail
        && *noun == verb.noun(false)
    {
        return (Quantity::TwiceX, 3);
    }
    if let [count, noun, ..] = tail {
        if *count == "x" && *noun == verb.noun(false) {
            return (Quantity::X, 2);
        }
        let count = if *count == "another" { "a" } else { count };
        if let Some(n) = number(count)
            && *noun == verb.noun(n == 1)
        {
            return (Quantity::Fixed(n), 2);
        }
    }
    // "Discard a land card": the filter's own spans prove its qualities.
    if matches!(verb, ActionVerb::Discard)
        && let [count, rest @ ..] = tail
        && let Some(n) = number(count)
        && let Some(noun) = rest.iter().position(|word| *word == verb.noun(n == 1))
        && rest[..noun]
            .iter()
            .all(|word| number(word).is_none() && !matches!(*word, "," | "." | ";" | ":"))
    {
        return (Quantity::Fixed(n), noun + 2);
    }
    if matches!(verb, ActionVerb::Draw)
        && let [count, "additional", noun, ..] = tail
        && let Some(n) = number(count)
        && *noun == verb.noun(n == 1)
    {
        return (Quantity::Fixed(n), 3);
    }
    (Quantity::Expression, 0)
}

fn counter_multiplier<'a>(tail: &'a [&'a str]) -> Option<&'a [&'a str]> {
    let ["for", "each", rest @ ..] = tail else {
        return None;
    };
    let end = rest.windows(2).position(|word| word == ["counter", "on"])?;
    let counter = &rest[..end];
    // A predicate "for each creature ... with a counter on it" counts
    // objects, not the counters on that set.
    (!counter
        .iter()
        .any(|word| matches!(*word, "with" | "without")))
    .then_some(counter)
}

fn proved_quantity(action: &Action<'_>, tail: &[&str]) -> Option<usize> {
    if action.up_to {
        let exact = Action {
            up_to: false,
            ..*action
        };
        return Some(2 + proved_quantity(&exact, tail.strip_prefix(&["up", "to"])?)?);
    }
    let (printed, count) = printed_quantity(action, tail);
    let after = &tail[count..];
    let counter = counter_multiplier(after);
    let count = match (action.quantity, counter) {
        (Quantity::PerCounter(factor, name), Some(words))
            if printed == Quantity::Fixed(factor) && words.iter().copied().eq(name.split(' ')) =>
        {
            // The account's reference proof binds the counted object.
            count + words.len() + 4
        }
        // CR 122.1: "for each poison counter they have".
        (Quantity::PerCounter(factor, name), None)
            if printed == Quantity::Fixed(factor)
                && let Some(rest) = after.strip_prefix(&["for", "each"])
                && let Some(at) = rest.iter().position(|word| *word == "counter")
                && rest[..at].iter().copied().eq(name.split(' ')) =>
        {
            count + at + 3
        }
        // The vote lowerer binds the word to its enclosing vote.
        (Quantity::PerVote(factor, word), None)
            if printed == Quantity::Fixed(factor)
                && after.len() >= 4
                && after[..2] == ["for", "each"]
                && after[2] == word
                && after[3] == "vote" =>
        {
            count + 4
        }
        // CR 608.2h: "[N] for each [thing | player | time] ...". The typed
        // lowerer proves what is counted.
        (Quantity::PerEach(factor), _)
            if printed == Quantity::Fixed(factor) && after.starts_with(&["for", "each"]) =>
        {
            count + 2
        }
        // CR 608.2h: "[N] for each color among permanents you control",
        // "for each different power among creatures", "for each of its
        // colors". The printed characteristic must be the counted one; the
        // typed lowerer proves the set's own filter.
        (Quantity::PerDistinct(factor, characteristic), None)
            if printed == Quantity::Fixed(factor) =>
        {
            let ["for", "each", rest @ ..] = after else {
                return None;
            };
            let named = |words: &[&str]| {
                let mut words = words.iter().map(|word| word.trim_end_matches('s'));
                words.by_ref().eq(characteristic.split('-'))
            };
            let words = characteristic.split('-').count();
            let end = rest
                .iter()
                .position(|word| matches!(*word, "," | "." | "and"))?;
            let at = (rest[..end].windows(words)).position(named)?;
            count + 2 + at + words
        }
        (quantity, None) if quantity == printed => count,
        _ => return None,
    };
    let random =
        matches!(action.verb, ActionVerb::Discard) && tail[count..].starts_with(&["at", "random"]);
    if random != action.random {
        return None;
    }
    let count = count + 2 * usize::from(random);
    let multiplier = &tail[count..];
    // The literal factor cannot stand in for an entire printed set count.
    // The typed lowerer checks the set predicate itself.
    if multiplier.starts_with(&["for", "each"]) != action.for_each.is_some() {
        return None;
    }
    Some(count + linked_words(action, multiplier)?)
}

// CR 608.2c, 701.9c, 701.17c: the literal count can be a multiplier of
// an earlier result. Prove the card noun and result words at this action;
// the linked-result lowerer separately proves the producer and ordering.
fn linked_read(filter: &ast::ObjectFilter) -> Option<&'static [&'static str]> {
    use ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner as Owner;
    use ast::ObjectRelationEventResultEvent as Event;
    match filter.relation.as_deref()? {
        ast::ObjectRelation::EventResult(result)
            if result.scope == ast::ObjectRelationEventResultScope::ThisWay =>
        {
            Some(match result.event {
                Event::Discard => &["discarded"],
                Event::Draw => &["drawn"],
                Event::Mill => &["milled"],
                Event::Exile => &["exiled"],
                Event::Return => &["returned"],
                _ => return None,
            })
        }
        ast::ObjectRelation::ZoneChange(result)
            if result.scope.is_some() && result.to.zone == ast::Zone::Graveyard =>
        {
            Some(match result.to.owner.as_deref()? {
                Owner::Your => &["put", "into", "your", "graveyard"],
                Owner::Their => &["put", "into", "their", "graveyard"],
                Owner::ThatPlayer => &["put", "into", "that", "player's", "graveyard"],
                _ => return None,
            })
        }
        _ => None,
    }
}

fn linked_words(action: &Action<'_>, tail: &[&str]) -> Option<usize> {
    let typed = action
        .for_each
        .and_then(|filter| Some((filter, linked_read(filter)?)));
    let printed = (|| {
        let ["for", "each", rest @ ..] = tail else {
            return None;
        };
        let noun = rest.iter().position(|word| *word == "card")?;
        let after_noun = &rest[noun + 1..];
        let end = after_noun
            .windows(2)
            .position(|phrase| phrase == ["this", "way"])?;
        let reading = &after_noun[..end];
        // The fixed multiplier shares this literal syntax only with card
        // result counts, whose action or destination follows the noun.
        if !matches!(
            reading,
            ["discarded" | "drawn" | "milled" | "exiled" | "returned"] | ["put", "into", ..]
        ) {
            return None;
        }
        Some((&rest[..noun], reading, noun + end + 5))
    })();
    match (typed, printed) {
        (None, None) => Some(0),
        (Some((filter, reading)), Some((qualities, printed, consumed)))
            if reading == printed
                && filter.cls == Some(ast::ObjectFilterCls::Card)
                && filter.types.as_deref().unwrap_or_default() == qualities =>
        {
            Some(consumed)
        }
        _ => None,
    }
}

fn imperative_prefix(words: &[&str]) -> bool {
    matches!(
        words.strip_prefix(&["you"]).unwrap_or(words),
        [
            "add"
                | "choose"
                | "create"
                | "deal"
                | "destroy"
                | "exile"
                | "get"
                | "look"
                | "prevent"
                | "put"
                | "return"
                | "reveal"
                | "sacrifice"
                | "scry"
                | "search"
                | "shuffle"
                | "skip"
                | "surveil"
                | "tap"
                | "untap",
            ..
        ]
    )
}

fn preceding_predicate(words: &[&str]) -> bool {
    let words = words
        .iter()
        .position(|word| !matches!(*word, "," | "and" | "then"))
        .map_or(&[][..], |start| &words[start..]);
    imperative_prefix(words)
        || words.iter().take(5).any(|word| {
            word.strip_suffix('s')
                .is_some_and(|root| imperative_prefix(&[root]))
        })
}

/// CR 608.2c: a leading explicit subject governs the next predicate even
/// when its own first predicate is outside the count families.
fn leading_subject(who: &ast::PlayerRef, prior: &[&str]) -> bool {
    let governs = |length: usize| {
        explicit_recipient(who, &prior[..length]) && preceding_predicate(&prior[length..=length])
    };
    // The target phrase ends at the first predicate after it.
    let target = matches!(prior, ["the", _, "of", "target", ..])
        .then(|| (4..prior.len()).find(|at| preceding_predicate(&prior[*at..=*at])))
        .flatten();
    (1..prior.len().min(4)).any(governs) || target.is_some_and(governs)
}

/// CR 701.55a: where the last option of a villainous choice begins in `head`:
/// after "faces a villainous choice —" or the "or" between its options.
fn villainous_option(head: &[&str]) -> Option<usize> {
    let faced = |at: usize| head[..=at].ends_with(&["a", "villainous", "choice"]);
    let start = (0..head.len()).rfind(|at| faced(*at))?;
    let between = (start + 2..head.len()).rfind(|at| head[at - 1..=*at] == [",", "or"]);
    Some(between.unwrap_or(start))
}

fn proves_recipient(
    action: &Action<'_>,
    head: &[&str],
    previous: Option<&ast::PlayerRef>,
    imperative: bool,
) -> bool {
    let head = match head {
        [subject @ .., "may" | "must" | "also"] => subject,
        _ => head,
    };
    // One clause may certify several sentences: the last names the subject.
    let stop = (head.iter().rposition(|word| *word == ".")).max(villainous_option(head));
    let head = stop.map_or(head, |at| {
        let sentence = &head[at + 1..];
        &sentence[instruction_start(sentence)..]
    });
    let previous = previous.filter(|_| stop.is_none());
    let subject = head.strip_prefix(&["you", "may", "have"]).unwrap_or(head);
    if explicit_recipient(action.who, subject) {
        return true;
    }
    let separator = head
        .iter()
        .rposition(|word| matches!(*word, "," | "and" | "then"));
    let (prior, subject) = separator.map_or((&[][..], head), |i| (&head[..i], &head[i + 1..]));
    let leading = previous.is_none() && leading_subject(action.who, prior);
    if !conjunction(head) && previous.is_none() && !leading && !preceding_predicate(prior) {
        return false;
    }
    if explicit_recipient(action.who, subject) {
        return true;
    }
    if !subject.is_empty() {
        return false;
    }
    match previous {
        Some(who) => who == action.who,
        None if imperative && matches!(action.who, ast::PlayerRef::You(_)) => {
            conjunction(head) || imperative_prefix(prior)
        }
        None => leading,
    }
}

fn adjacent_steps(earlier: &str, later: &str) -> bool {
    let (Some((first_list, first)), Some((second_list, second))) =
        (earlier.rsplit_once('/'), later.rsplit_once('/'))
    else {
        return false;
    };
    first_list == second_list
        && matches!((first.parse::<usize>(), second.parse()), (Ok(i), Ok(j))
                    if i.checked_add(1) == Some(j))
}

fn prove_clause(text: &str, actions: &[(&str, Action<'_>)]) -> Result<(), String> {
    // Catalog names have lexical quotes. Decode them only for a named
    // permanent test, before dropping quoted abilities.
    let text = if actions.iter().any(|(_, action)| matches!(action.who,
        ast::PlayerRef::Filtered(group) if group.filter.controls.as_ref().is_some_and(|c| c.filter.name.is_some())))
    {
        rules_text(&crate::normalization::literal_spelling(text))
    } else {
        rules_text(text)
    };
    let words = words(&text);
    let mut at = instruction_start(&words);
    let mut previous: Option<(&str, &ast::PlayerRef)> = None;
    for (path, action) in actions {
        let (base, singular) = action.verb.verb();
        let rest = &words[at..];
        let index = rest
            .iter()
            .enumerate()
            // CR 614.10: "skips that draw" names the draw; it orders none.
            // "Discards that card" is a chosen card's own action.
            .position(|(i, word)| {
                let skipped = matches!(rest[..i], [.., "skip" | "skips", "that"]);
                let chosen = rest[i + 1..].starts_with(&["that", "card"]);
                (*word == base || *word == singular) && !skipped && !chosen
            })
            .ok_or_else(|| format!("printed:action:{path}"))?;
        let (head, predicate) = rest.split_at(index);
        let related = previous
            .filter(|(earlier, _)| adjacent_steps(earlier, path))
            .map(|(_, who)| who);
        if !proves_recipient(action, head, related, predicate[0] == base) {
            return Err(format!("printed:recipient:{path}"));
        }
        let length = proved_quantity(action, &predicate[1..])
            .ok_or_else(|| format!("printed:count:{path}"))?;
        at += index + 1 + length;
        previous = Some((*path, action.who));
    }
    Ok(())
}

fn prove_option(
    path: &str,
    opt: &ast::ModalOption,
    text: &str,
    actions: &[(&str, Action<'_>)],
) -> Result<(), String> {
    // CR 207.2d, 700.2: the option's flavor label takes no action and
    // each option sentence owns only the steps of its typed sentence.
    let invalid = || format!("printed:action-span:{path}");
    let body = match opt.label.as_deref() {
        Some(label) => text
            .strip_prefix(label)
            .and_then(|text| text.strip_prefix(" — "))
            .ok_or_else(invalid)?,
        None => text,
    };
    let pieces = clauses(body, '.');
    if pieces.len() != opt.effects.len() {
        return Err(invalid());
    }
    let mut accounted = 0;
    for (i, (start, end)) in pieces.into_iter().enumerate() {
        let sentence = format!("{path}/effects/{i}");
        let steps: Vec<_> = actions
            .iter()
            .copied()
            .filter(|(path, _)| contains_path(&sentence, path))
            .collect();
        accounted += steps.len();
        if !steps.is_empty() {
            prove_clause(&body[start..end], &steps)?;
        }
    }
    if accounted != actions.len() {
        return Err(invalid());
    }
    Ok(())
}

/// CR 608.2c: only the actor changes when a sentence repeats the previous
/// instruction. Compare the entire typed sentence, including computed amounts.
fn repeats(previous: &ast::Sentence, current: &ast::Sentence, actor: &ast::PlayerRef) -> bool {
    if previous.condition.is_some()
        || previous.condition_kind.is_some()
        || previous.condition_position.is_some()
        || previous.after_conditional.is_some()
        || previous.otherwise.is_some()
        || previous.bindings.is_some()
    {
        return false;
    }
    let mut expected = previous.clone();
    let who = match expected.steps.as_mut_slice() {
        [ast::Effect::Draw(s)] if s.optional.is_none() => &mut s.who,
        [ast::Effect::Mill(s)] if s.optional.is_none() => &mut s.who,
        [ast::Effect::Variant98(s)] if s.optional.is_none() => &mut s.who,
        _ => return false,
    };
    if !matches!(**who, ast::PlayerRef::You(_)) {
        return false;
    }
    **who = actor.clone();
    expected == *current
}

pub(in crate::compose) fn action_operands(
    ability: &ast::Ability,
    line: &str,
    spans: &BlockResolutionSpans,
) -> Result<(), String> {
    let mut clauses: Vec<_> = spans
        .certificate
        .segments
        .iter()
        .filter_map(|segment| {
            let SpanSegment::Fields(segment) = segment else {
                return None;
            };
            Some((segment, Vec::new()))
        })
        .collect();
    let mut actions = Vec::new();
    let mut nested = Vec::new();
    let mut options = BTreeMap::new();
    let mut sentences = BTreeMap::new();
    let repeats_action = rules_text(line).contains("does the same");
    ability.visit_nodes(|path, node| match node {
        ast::AbilityNode::Sentence(sentence) if repeats_action && !path.contains("/options/") => {
            sentences.insert(path.to_owned(), sentence);
        }
        // A quoted ability has its own text and proof scope.
        ast::AbilityNode::Ability(_) if !path.is_empty() => nested.push(path.to_owned()),
        ast::AbilityNode::Effect(ast::Effect::Modal(modal)) => {
            for (i, opt) in modal.options.iter().enumerate() {
                options.insert(format!("{path}/options/{i}"), opt);
            }
        }
        ast::AbilityNode::Effect(effect) => {
            if let Some(action) = Action::of(effect)
                && !nested.iter().any(|parent| contains_path(parent, path))
            {
                actions.push((path.to_owned(), action));
            }
        }
        _ => {}
    });
    for (path, action) in &actions {
        let owned = clauses
            .iter_mut()
            .filter_map(|(clause, owned)| {
                let depth = clause
                    .fields
                    .iter()
                    .filter(|field| {
                        // CR 614.15: the sentence owns the original action,
                        // and the folded range names the replacement step.
                        contains_path(field, path)
                            && !path.strip_prefix(field.as_str()).is_some_and(|tail| {
                                tail == "/original" || tail.starts_with("/original/")
                            })
                    })
                    .map(String::len)
                    .max()?;
                Some((depth, Some(owned)))
            })
            .reduce(|best, next| match next.0.cmp(&best.0) {
                std::cmp::Ordering::Greater => next,
                std::cmp::Ordering::Less => best,
                std::cmp::Ordering::Equal => (best.0, None),
            })
            .and_then(|(_, owned)| owned)
            .ok_or_else(|| format!("printed:action-span:{path}"))?;
        owned.push((path.as_str(), *action));
    }
    let mut proved = None;
    for (segment, actions) in clauses {
        let prior = proved.take();
        if actions.is_empty() {
            continue;
        }
        let offset = |value| usize::try_from(value).map_err(|_| "printed:action-span");
        let text = line
            .get(offset(segment.start)?..offset(segment.end)?)
            .ok_or("printed:action-span")?;
        match segment.fields.as_slice() {
            [path] if let Some(opt) = options.get(path) => prove_option(path, opt, text, &actions)?,
            _ => {
                let sentence = match actions.as_slice() {
                    [(path, action)] => path
                        .strip_suffix("/steps/0")
                        .and_then(|at| sentences.get(at).map(|s| (at, *s, action.who))),
                    _ => None,
                };
                if let Some((at, current, actor)) = sentence
                    && let Some((before, previous)) = prior
                    && adjacent_steps(before, at)
                    && let Some(head) = rules_text(text).trim().strip_suffix(" does the same.")
                    && explicit_recipient(actor, &head.split_whitespace().collect::<Vec<_>>())
                    && repeats(previous, current, actor)
                {
                    continue;
                }
                if repeats_action && rules_text(text).contains("does the same") {
                    return Err(format!("printed:action:{}", actions[0].0));
                }
                prove_clause(text, &actions)?;
                proved = sentence.map(|(at, sentence, _)| (at, sentence));
            }
        }
    }
    Ok(())
}
