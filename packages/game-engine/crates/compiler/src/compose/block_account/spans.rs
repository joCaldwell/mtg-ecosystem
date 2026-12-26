//! Prove the correspondence between printed clauses and AST fields.
use super::*;

enum Owner {
    Fields(Vec<String>),
    Bullet,
}

/// CR 706.3a: the rows of the result table the block's last step prints,
/// with the roll's sentence and the rows' pointer.
fn dice_table(
    effects: &[ast::Sentence],
) -> Option<(String, String, &[ast::DiceResultTableRowsItem])> {
    let i = effects.len().checked_sub(1)?;
    let j = effects[i].steps.len().checked_sub(1)?;
    let ast::Effect::RollDice(roll) = &effects[i].steps[j] else {
        return None;
    };
    let table = roll.table.as_deref()?;
    Some((
        format!("/effects/{i}"),
        format!("/effects/{i}/steps/{j}/table/rows"),
        &table.rows,
    ))
}

/// A row's printed results ("1—9", "20", "15+", "9 or less") are exactly its
/// range.
fn printed_dice_range(printed: &str, range: &ast::DiceRange) -> bool {
    let number = |text: &str| text.parse::<i64>().ok();
    match range {
        ast::DiceRange::Exact(exact) => number(printed) == Some(exact.value),
        ast::DiceRange::Closed(closed) => {
            printed.split_once(['—', '-']).is_some_and(|(low, high)| {
                number(low) == Some(closed.minimum) && number(high) == Some(closed.maximum)
            })
        }
        ast::DiceRange::Variant2(open) => {
            let bound = match open.range {
                ast::DiceRangeVariant2Range::AtLeast => printed.strip_suffix('+'),
                ast::DiceRangeVariant2Range::AtMost => printed.strip_suffix(" or less"),
            };
            bound.and_then(number) == Some(open.value)
        }
        ast::DiceRange::AnyOf(_) => false,
    }
}

/// A trigger comma followed by another item in the same printed list.
fn list_tail(after_comma: &str) -> bool {
    let Some(mut rest) = after_comma.strip_prefix(' ') else {
        return false;
    };
    if let Some(non) = rest.strip_prefix("non")
        && let Some((modifier, _)) = non.split_once([' ', ','])
        && !modifier.is_empty()
        && modifier
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b == b'-')
    {
        return true;
    }
    loop {
        if rest.starts_with("and ") || rest.starts_with("or ") || rest.starts_with("and/or ") {
            return true;
        }
        let Some((item, tail)) = rest.split_once(", ") else {
            return false;
        };
        if item.is_empty() || item.contains([',', '.', ' ']) {
            return false;
        }
        rest = tail;
    }
}

/// The fields that limit a whole ability, each printed as sentences after it.
const LIMITS: [&str; 7] = [
    "/actionLimit",
    "/costModifications",
    "/limit",
    "/paymentRestriction",
    "/permission",
    "/restriction",
    "/variableConstraints",
];

/// What a printed sentence belongs to.
enum Sentence {
    /// The block's next sentence.
    Next,
    /// CR 608.2c: what the next sentence asks first ("Any player may have it
    /// deal 5 damage to them. If no one does, …").
    Opens,
    /// CR 608.2c: an earlier sentence, whose field at this path it completes.
    Of(String),
    /// CR 602.5, 603.2h: the field that limits the whole ability.
    Limit(String),
}

/// What the sentence that ends at a stop of `owner` belongs to, after the
/// first `known` of the block's sentences. The archive proves the owner: the
/// innermost node the parser read the stop into.
fn belongs(owner: &str, fields: &SpanFields<'_>, known: usize) -> Proof<Sentence> {
    let refused = || no("spans:sentences");
    // A sentence the parser recorded no node for. One that completes
    // another always names what it fills in.
    if owner.is_empty() && fields.block.effects.is_some_and(|all| known < all.len()) {
        return Ok(Sentence::Next);
    }
    // CR 614.15: a paragraph replaces all that the one before it says.
    if owner.is_empty()
        && let Some(last) = fields.block.effects.and_then(<[_]>::last)
        && let Some((_, replacement)) = self_replacement(last)
        && let ast::EffectSelfReplacementOriginal::InstructionSequence(all) = &*replacement.original
        && all.sequence.len() > 1
    {
        return Ok(Sentence::Of(format!("/effects/{}", known - 1)));
    }
    let Some(below) = owner.strip_prefix("/effects/") else {
        let field = owner.split('/').nth(1).filter(|field| !field.is_empty());
        return field
            .map(|field| Sentence::Limit(format!("/{field}")))
            .ok_or_else(refused);
    };
    let (index, below) = below.split_at(below.find('/').unwrap_or(below.len()));
    let index: usize = index.parse().map_err(|_| refused())?;
    let effects = fields.block.effects.map_or(0, <[_]>::len);
    if index == known && index < effects {
        return Ok(match below {
            "/condition" => Sentence::Opens,
            _ => Sentence::Next,
        });
    }
    // A step the account joined to the one before it leaves its stop.
    let joined = index == effects && index == known;
    if index > known {
        return Err(refused());
    }
    // "Round down each time." completes two of the sentence's fields.
    if below.is_empty() && !joined {
        return Ok(Sentence::Of(format!("/effects/{index}")));
    }
    let sentence = format!("/effects/{}", if joined { index - 1 } else { index });
    let mut path = if joined { "" } else { below };
    while !path.is_empty() && !fields.completes(&format!("{sentence}{path}")) {
        path = &path[..path.rfind('/').expect("a pointer")];
    }
    Ok(Sentence::Of(format!("{sentence}{path}")))
}

/// CR 608.2c: one printed sentence that states several of the block's
/// sentences, `known` up to the one its stop belongs to ("A, then B if X").
/// Their recorded words must follow each other and fill `range`.
fn parts(
    line: &ingest::SourceLine,
    (a, b): (usize, usize),
    indices: std::ops::RangeInclusive<usize>,
) -> Proof<Vec<(usize, usize, Vec<String>)>> {
    let refused = || no("spans:sentences");
    let mut parts: Vec<(usize, usize, Vec<String>)> = vec![];
    for index in indices {
        let path = format!("/effects/{index}");
        let start = line.node_starts.get(&path).copied().flatten();
        let (start, end) = (start.zip(line.node_ends.get(&path).copied())).ok_or_else(refused)?;
        let before = parts.last().map_or(a, |part| part.1);
        if start < before || start >= end || !line.text[before..start].trim().is_empty() {
            return Err(refused());
        }
        parts.push((start, end, vec![path]));
    }
    let whole = parts.last().is_some_and(|part| part.1 == b);
    whole.then_some(parts).ok_or_else(refused)
}

fn chapter_prefix(body: &str) -> Option<usize> {
    let (numerals, _) = body.split_once(" — ")?;
    numerals
        .split(", ")
        .all(|n| !n.is_empty() && n.bytes().all(|b| matches!(b, b'I' | b'V' | b'X')))
        .then_some(numerals.len() + " —".len())
}

/// The block's span certificate over its printed line.
pub(super) fn spans(
    ability: &ast::Ability,
    fields: &SpanFields<'_>,
    line: &ingest::SourceLine,
) -> Proof<BlockResolutionSpans> {
    let text = line.text.as_str();
    let mut lines = text.split('\n');
    let header = lines.next().unwrap_or_default();
    let mut segments: Vec<(usize, usize, Vec<String>)> = vec![];
    let rest: Vec<String> = fields
        .block
        .fields
        .iter()
        .filter(|&&field| !matches!(field, "effects" | "abilityWord" | "chapters"))
        .map(|field| format!("/{field}"))
        .collect();
    // CR 715.2, 207.2c–d: a chapter symbol precedes the optional
    // flavor word. Each has its own printed field, before the effects.
    let mut pos = 0;
    if matches!(ability, ast::Ability::Chapter(_)) {
        let end = chapter_prefix(header).ok_or_else(|| no("spans:chapter"))?;
        segments.push((0, end, vec!["/chapters".into()]));
        pos = end + 1;
    }
    if let Some(label) = fields.block.ability_word {
        let opening = format!("{label} — ");
        if !header[pos..].starts_with(&opening) {
            return Err(no("spans:ability-word"));
        }
        segments.push((pos, pos + opening.len() - 1, vec!["/abilityWord".into()]));
        pos += opening.len();
    }
    let body = &header[pos..];
    let lead = body.len() - body.trim_start().len();
    match fields.block.effects {
        None => {
            if !body.trim().is_empty() {
                segments.push((pos + lead, pos + body.trim_end().len(), vec![String::new()]));
            }
        }
        Some(effects) => {
            let mut prefix = 0;
            if matches!(
                ability,
                ast::Ability::Activated(_) | ast::Ability::Loyalty(_)
            ) {
                prefix = clauses(body, ':')
                    .first()
                    .ok_or_else(|| no("spans:cost"))?
                    .1;
            } else if let ast::Ability::Triggered(triggered) = ability {
                let commas: Vec<(usize, usize)> = clauses(body, ',')
                    .into_iter()
                    .filter(|c| !list_tail(&body[c.1..]))
                    .collect();
                prefix = commas.first().ok_or_else(|| no("spans:trigger"))?.1;
                if triggered.condition.is_some() {
                    if !body[prefix..].trim_start().starts_with("if ") {
                        return Err(no("spans:trigger-if"));
                    }
                    prefix = commas
                        .iter()
                        .find(|c| c.0 >= prefix)
                        .ok_or_else(|| no("spans:trigger-if"))?
                        .1;
                }
            } else if !rest.is_empty() && !matches!(ability, ast::Ability::Spell(_)) {
                return Err(no("spans:fields"));
            }
            let sentences: Vec<(usize, usize)> = clauses(&body[prefix..], '.')
                .into_iter()
                .map(|(a, b)| (prefix + a, prefix + b))
                .collect();
            if prefix > 0 {
                if rest.is_empty() {
                    return Err(no("spans:prefix"));
                }
                segments.push((pos + lead, pos + prefix, rest.clone()));
            }
            let mut known = 0;
            let mut limits = BTreeSet::new();
            for (a, b) in sentences {
                let (a, b) = (pos + a, pos + b);
                // A quoted ability's full stop ends the sentence around it.
                let stop = a + text[a..b].trim_end_matches(['"', '”', '\'', '’']).len();
                let owner = line.stops.get(&stop);
                let split = owner.and_then(|owner| {
                    let index = owner.strip_prefix("/effects/")?.split('/').next()?;
                    (index.parse().ok()).filter(|&last: &usize| last > known)
                });
                if let Some(last) = split.filter(|_| limits.is_empty()) {
                    segments.extend(parts(line, (a, b), known..=last)?);
                    known = last + 1;
                    continue;
                }
                let place = match owner {
                    Some(owner) => belongs(owner, fields, known)?,
                    // No stop ends the last sentence ("Choose one —").
                    None => Sentence::Next,
                };
                if !limits.is_empty() && !matches!(place, Sentence::Limit(_)) {
                    return Err(no("spans:sentences"));
                }
                let owner = match place {
                    Sentence::Next => {
                        known += 1;
                        vec![format!("/effects/{}", known - 1)]
                    }
                    Sentence::Opens => vec![format!("/effects/{known}")],
                    Sentence::Of(field) => vec![field],
                    Sentence::Limit(field) if rest.contains(&field) => {
                        limits.insert(field);
                        rest.clone()
                    }
                    Sentence::Limit(_) => return Err(no("spans:sentences")),
                };
                segments.push((a, b, owner));
            }
            // Every limit the ability carries is printed, two of them maybe
            // in one sentence ("Any player may activate this ability but
            // only as a sorcery").
            let limited = segments.iter().filter(|(_, _, fields)| *fields == rest);
            let limited: Vec<_> = limited.map(|&(start, end, _)| start..end).collect();
            let printed = |limit: &str| {
                limits.contains(limit)
                    || (line.node_starts.get(limit).copied().flatten())
                        .is_some_and(|start| limited.iter().any(|range| range.contains(&start)))
            };
            let unprinted = LIMITS
                .iter()
                .any(|&limit| rest.iter().any(|field| field == limit) && !printed(limit));
            if known != effects.len() || unprinted {
                return Err(no("spans:sentences"));
            }
        }
    }
    let mut out: Vec<(usize, usize, Owner)> = vec![];
    let mut add = |start: usize, end: usize, owner: Owner| {
        if let (Owner::Fields(fields), Some((_, last_end, Owner::Fields(last)))) =
            (&owner, out.last_mut())
            && last == fields
            && *last_end <= start
        {
            *last_end = (*last_end).max(end);
            return;
        }
        out.push((start, end, owner));
    };
    for (start, end, fields) in segments {
        add(start, end, Owner::Fields(fields));
    }
    let options: Vec<&str> = lines.collect();
    if let Some((roll, pointer, rows)) = fields.block.effects.and_then(dice_table)
        && !options.is_empty()
    {
        // CR 706.3a: one printed "<results> | <instruction>" line per row,
        // or "<results> — <instruction>", its label before the instruction;
        // the results are the roll's table, checked here, and the
        // instruction all of the row's sentences.
        if options.len() != rows.len() || rows.iter().any(|row| row.effects.is_empty()) {
            return Err(no("spans:table"));
        }
        let mut base = header.len() + 1;
        for (index, (line, row)) in options.iter().zip(rows).enumerate() {
            let (range, body) = line
                .split_once(" | ")
                .or_else(|| line.split_once(" — "))
                .ok_or_else(|| no("spans:table"))?;
            let labelled = (row.label.as_deref()).is_none_or(|label| {
                (body.strip_prefix(label)).is_some_and(|b| b.starts_with(" — "))
            });
            if !labelled {
                return Err(no("spans:table"));
            }
            let separator = line.len() - range.len() - body.len();
            if !printed_dice_range(range, &row.range) {
                return Err(no("spans:table-range"));
            }
            add(
                base,
                base + range.len() + separator - 1,
                Owner::Fields(vec![roll.clone()]),
            );
            let start = base + range.len() + separator;
            add(
                start,
                start + body.trim_end().len(),
                Owner::Fields(
                    (0..row.effects.len())
                        .map(|sentence| format!("{pointer}/{index}/effects/{sentence}"))
                        .collect(),
                ),
            );
            base += line.len() + 1;
        }
    } else if let [line] = options.as_slice()
        && let Some(effects) = fields.block.effects
        && let Some(i) = effects.len().checked_sub(1)
        && let Some((step, rider)) = self_replacement(&effects[i])
        && let Some(label) = rider.ability_word.as_deref()
        && let Some(rest) = line.strip_prefix(&format!("{label} — "))
        && rest.contains(" instead")
    {
        // CR 207.2c, 614.1a: one "<ability word> — ... instead" line prints
        // the self-replacement of the block's last sentence, the label its
        // `abilityWord`.
        let base = header.len() + 1;
        add(
            base,
            base + line.trim_end().len(),
            Owner::Fields(vec![format!("/effects/{i}/{step}")]),
        );
    } else if !options.is_empty() {
        if options
            .iter()
            .any(|l| !(l.starts_with("• ") || l.starts_with("+ ")))
        {
            return Err(no("spans:bullet"));
        }
        let pointer = fields
            .options(options.len())
            .ok_or_else(|| no("spans:options"))?;
        let mut base = header.len() + 1;
        for (index, line) in options.iter().enumerate() {
            let mark = line.chars().next().map_or(0, char::len_utf8);
            add(base, base + mark, Owner::Bullet);
            let body = &line[mark + 1..];
            add(
                base + mark + 1,
                base + mark + 1 + body.trim_end().len(),
                Owner::Fields(vec![format!("{pointer}/{index}")]),
            );
            base += line.len() + 1;
        }
    }
    let offset = |value| i64::try_from(value).map_err(|_| no("spans:offset"));
    let segments = out
        .into_iter()
        .map(|(start, end, owner)| {
            let (start, end) = (offset(start)?, offset(end)?);
            Ok(match owner {
                Owner::Fields(fields) => {
                    SpanSegment::Fields(Box::new(SpanSegmentFields { start, end, fields }))
                }
                Owner::Bullet => SpanSegment::Trivia(Box::new(SpanSegmentTrivia {
                    start,
                    end,
                    trivia: LitBullet::Bullet,
                })),
            })
        })
        .collect::<Proof<_>>()?;
    Ok(BlockResolutionSpans {
        certificate: Box::new(SpanCertificate {
            bytes: offset(text.len())?,
            segments,
        }),
    })
}

fn one_step(sentence: &ast::Sentence, predicate: impl Fn(&ast::Effect) -> bool) -> Option<usize> {
    let mut matching = sentence
        .steps
        .iter()
        .enumerate()
        .filter_map(|(index, step)| predicate(step).then_some(index));
    let first = matching.next()?;
    matching.next().is_none().then_some(first)
}

/// The one self-replacement step of a sentence's effect.
fn self_replacement(sentence: &ast::Sentence) -> Option<(String, &ast::EffectSelfReplacement)> {
    let mut paths = sentence
        .steps
        .iter()
        .enumerate()
        .filter_map(|(j, step)| match step {
            ast::Effect::SelfReplacement(rider) => Some((format!("steps/{j}"), &**rider)),
            ast::Effect::CreateReflexiveTrigger(trigger)
                if let [body] = trigger.effects.as_slice() =>
            {
                let k = one_step(body, |step| matches!(step, ast::Effect::SelfReplacement(_)))?;
                let ast::Effect::SelfReplacement(rider) = &body.steps[k] else {
                    return None;
                };
                Some((format!("steps/{j}/effects/0/steps/{k}"), &**rider))
            }
            _ => None,
        });
    let path = paths.next()?;
    paths.next().is_none().then_some(path)
}
