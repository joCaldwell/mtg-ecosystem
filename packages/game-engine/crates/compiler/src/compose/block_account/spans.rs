//! Prove the correspondence between printed clauses and AST fields.
use super::*;
mod fold;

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

/// A row's printed results ("1—9", "20", "15+") are exactly its range.
fn printed_dice_range(printed: &str, range: &ast::DiceRange) -> bool {
    let number = |text: &str| text.parse::<i64>().ok();
    match range {
        ast::DiceRange::Exact(exact) => number(printed) == Some(exact.value),
        ast::DiceRange::Closed(closed) => printed.split_once('—').is_some_and(|(low, high)| {
            number(low) == Some(closed.minimum) && number(high) == Some(closed.maximum)
        }),
        ast::DiceRange::Variant2(open) => {
            open.range == ast::DiceRangeVariant2Range::AtLeast
                && printed
                    .strip_suffix('+')
                    .is_some_and(|low| number(low) == Some(open.value))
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

const ACTION_LIMIT: &str = "Do this only once each turn";

/// CR 107.3f: the block's own maximum for the X of its one payment.
const X_MAXIMUM: &str = "X can't be greater than ";

/// `once` holds the limits printed exactly once each, as the block carries
/// them: CR 603.2h's "Do this only once each turn." and an X maximum.
fn printed_limit(sentence: &str, once: &[&str]) -> bool {
    once.iter().any(|limit| sentence.starts_with(limit))
        || sentence.starts_with("Activate only")
        || sentence.starts_with("Activate this ability only")
        || sentence.starts_with("Activate no more")
        || sentence.starts_with("This ability triggers only")
        || sentence.starts_with("This ability costs")
        || sentence.starts_with("Any player may activate")
        || sentence.starts_with("You may activate")
        || sentence.starts_with("It can be activated")
        || sentence.starts_with("Spend only")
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
    text: &str,
) -> Proof<BlockResolutionSpans> {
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
            // CR 601.2b-c, 700.2a/d: a conditional count, permission to
            // repeat or distinct-player rule completes the same
            // declaration. The modal lowerer checks both sentences
            // against the declared choice.
            let sentences = match (sentences.as_slice(), effects) {
                ([(start, _), (_, end)], [effect])
                    if matches!(effect.steps.as_slice(),
                        [ast::Effect::Modal(modal)] if modal.conditional_count.is_some()
                            || modal.allow_repeat.is_some()
                            || modal.distinct_target_players.is_some()) =>
                {
                    vec![(*start, *end)]
                }
                _ => sentences,
            };
            if prefix > 0 {
                if rest.is_empty() {
                    return Err(no("spans:prefix"));
                }
                segments.push((pos + lead, pos + prefix, rest.clone()));
            }
            // Folded clauses complete an earlier sentence's field.
            let mut folded: Vec<(usize, usize, Vec<String>)> = vec![];
            let mut kept: Vec<(usize, usize)> = vec![];
            for (a, b) in sentences {
                let sentence = &body[a..b];
                let kept_len = kept.len();
                if !kept.is_empty() && sentence.starts_with("Spend this mana only") {
                    folded.push((a, b, vec![format!("/effects/{}", kept.len() - 1)]));
                } else if let Some(owner) = fold::owner(sentence, effects, kept_len)? {
                    if folded.iter().any(|(_, _, owners)| owners.contains(&owner)) {
                        return Err(no("spans:duplicate_owner"));
                    }
                    folded.push((a, b, vec![owner]));
                } else if let Some(i) = kept.len().checked_sub(1).filter(|&i| {
                    (sentence.starts_with("If that mana is spent")
                        || sentence.starts_with("If this mana is spent")
                        || sentence.starts_with("If you spend this mana")
                        || sentence.starts_with("When that mana is spent")
                        || sentence.starts_with("When you spend this mana"))
                        && effects.get(i).is_some_and(|sentence| {
                            matches!(sentence.steps.first(),
                                Some(ast::Effect::AddMana(mana)) if mana.riders.is_some())
                        })
                }) {
                    // CR 106.6: "If that mana is spent on …" ("If this
                    // mana is spent …", "If you spend this mana …", "When
                    // that mana is spent …", "When you spend this mana …")
                    // is the rider of the mana the sentence before it adds.
                    folded.push((a, b, vec![format!("/effects/{i}/steps/0/riders")]));
                } else if !kept.is_empty()
                    && matches!(
                        sentence,
                        "It can't be regenerated." | "They can't be regenerated."
                    )
                {
                    let i = kept.len() - 1;
                    let j = effects
                        .get(i)
                        .and_then(|sentence| {
                            one_step(sentence, |step| {
                                matches!(step, ast::Effect::Destroy(destroy)
                            if destroy.regeneration_forbidden.is_some())
                            })
                        })
                        .ok_or_else(|| no("spans:regeneration"))?;
                    folded.push((
                        a,
                        b,
                        vec![format!("/effects/{i}/steps/{j}/regenerationForbidden")],
                    ));
                } else if let Some(last) = kept.last_mut().filter(|_| {
                    matches!(
                        sentence,
                        "You may choose new targets for the copy."
                            | "You may choose new targets for the copies."
                            | "You may choose a new target for the copy."
                    ) && effects.get(kept_len - 1).is_some_and(optional_retarget)
                }) {
                    // CR 707.10c: a printed retarget sentence can continue
                    // the preceding instruction's copy.
                    last.1 = b;
                } else if let Some(last) = kept.last_mut().filter(|_| {
                    restates_types(sentence) && effects.get(kept_len - 1).is_some_and(adds_types)
                }) {
                    // CR 205.1b: "It's still a land" restates that the
                    // sentence before it adds types to the object's own.
                    last.1 = b;
                } else if let Some(last) = kept
                    .last_mut()
                    .filter(|_| rounds_each_time(ability, kept_len - 1, sentence))
                {
                    // CR 107.1a: "Round down each time." prints the rounding
                    // every half amount of the sentence before it carries.
                    last.1 = b;
                } else if let Some((i, j)) = kept_len
                    .checked_sub(1)
                    .filter(|_| restates_token(sentence))
                    .and_then(|i| Some(i).zip(created_token(effects.get(i)?)))
                {
                    // CR 111.4: the characteristics of the token the
                    // sentence before it creates, or only its quoted
                    // abilities.
                    let part = if quotes_only(sentence) {
                        "/abilities"
                    } else {
                        ""
                    };
                    folded.push((a, b, vec![format!("/effects/{i}/steps/{j}/token{part}")]));
                } else if let Some((i, j)) = kept_len
                    .checked_sub(1)
                    .filter(|_| sentence.contains(" prevented this way"))
                    .and_then(|i| {
                        let j = one_step(effects.get(i)?, |step| {
                            matches!(step, ast::Effect::PreventDamage(prevent)
                                if prevent.prevention.after.is_some())
                        })?;
                        Some((i, j))
                    })
                {
                    // CR 615.5: the follow-up of the prevention the
                    // sentence before it prints.
                    folded.push((
                        a,
                        b,
                        vec![format!("/effects/{i}/steps/{j}/prevention/after/0")],
                    ));
                } else if let Some(last) = kept.last_mut().filter(|_| {
                    matches!(effects, [only] if matches!(only.steps.as_slice(), [ast::SecretChoice(_)]))
                }) {
                    // "If each opponent chose ...", "Otherwise, ...": what the
                    // choices revealed bring about.
                    last.1 = b;
                } else if let Some(last) = kept.last_mut().filter(|_| {
                    let before = effects.get(kept_len - 1);
                    sentence.starts_with("Otherwise, ")
                        && before.is_some_and(|sentence| sentence.otherwise.is_some())
                        || (sentence.starts_with("If no one does, ")
                            || sentence.starts_with("If a player does, "))
                            && before.is_some_and(|sentence| {
                                matches!(
                                    sentence.condition.as_deref(),
                                    Some(ast::Condition::HasDamageDealt(_))
                                )
                            })
                }) {
                    // CR 608.2c: "Otherwise, ..." prints the alternative
                    // steps of the sentence before it, and "If no one does,
                    // ..." what depends on an offer of damage.
                    last.1 = b;
                } else if let Some(j) = kept
                    .len()
                    .checked_sub(1)
                    .filter(|_| sentence.contains(" instead"))
                    .and_then(|i| Some(self_replacement(effects.get(i)?)?.0))
                {
                    // CR 614.1a, 614.6: "... instead" completes the
                    // self-replacement step of the sentence before it.
                    folded.push((a, b, vec![format!("/effects/{}/{j}", kept.len() - 1)]));
                } else if let Some((i, j, k)) = kept_len
                    .checked_sub(1)
                    .filter(|_| sentence.starts_with("If "))
                    .and_then(|i| delayed_sentence(effects, i, folded.len()))
                {
                    // CR 603.7: the next sentence of the delayed trigger
                    // the sentence before it creates.
                    folded.push((a, b, vec![format!("/effects/{i}/steps/{j}/effects/{k}")]));
                } else if let Some((i, j, k)) = kept_len
                    .checked_sub(1)
                    .filter(|_| sentence.starts_with("If "))
                    .and_then(|i| {
                        let j = one_step(effects.get(i)?, |step| {
                            matches!(step, ast::Effect::FlipCoin(_))
                        })?;
                        let ast::Effect::FlipCoin(flip) = &effects[i].steps[j] else {
                            return None;
                        };
                        let outcomes = format!("/effects/{i}/steps/{j}/outcomes/");
                        let k = folded
                            .iter()
                            .filter(|(_, _, owners)| {
                                owners.iter().any(|o| o.starts_with(&outcomes))
                            })
                            .count();
                        // One printed sentence for each outcome's one sentence.
                        (flip.outcomes.as_ref()?.get(k)?.effects.len() == 1).then_some((i, j, k))
                    })
                {
                    // CR 705.2: each "If you win/lose the flip, ..." prints
                    // the next outcome of the flip the sentence before it
                    // prints.
                    folded.push((
                        a,
                        b,
                        vec![format!("/effects/{i}/steps/{j}/outcomes/{k}/effects/0")],
                    ));
                } else if let Some(i) = kept_len.checked_sub(1).filter(|i| {
                    sentence.starts_with("If two or more ")
                        && (effects.get(*i)).is_some_and(|before| {
                            (before.steps.iter())
                                .any(|step| crate::rules::tied_operand(step).is_some())
                        })
                }) {
                    // CR 608.2d: "If two or more are tied, you choose one"
                    // says who breaks the tie of the sentence before it.
                    folded.push((a, b, vec![format!("/effects/{i}")]));
                } else {
                    kept.push((a, b));
                }
            }
            let once: Vec<&str> = match ability {
                ast::Ability::Triggered(triggered) => [
                    (triggered.action_limit.is_some(), ACTION_LIMIT),
                    (
                        triggered.variable_constraints.is_some()
                            && super::super::control::priced_x(
                                &triggered.effects,
                                triggered.variable_constraints.as_deref(),
                            )
                            .is_some(),
                        X_MAXIMUM,
                    ),
                ]
                .into_iter()
                .filter_map(|(carried, limit)| carried.then_some(limit))
                .collect(),
                _ => vec![],
            };
            let mut n = kept.len();
            let mut limits = vec![];
            while n > effects.len() && printed_limit(&body[kept[n - 1].0..kept[n - 1].1], &once) {
                limits.insert(0, kept[n - 1]);
                n -= 1;
            }
            if n != effects.len()
                || (!limits.is_empty() && rest.is_empty())
                || (prefix == 0 && !rest.is_empty() && limits.is_empty())
            {
                return Err(no("spans:sentences"));
            }
            // Each of them prints exactly one sentence.
            if once.iter().any(|limit| {
                let printed = |(a, b): &&(usize, usize)| body[*a..*b].starts_with(limit);
                limits.iter().filter(printed).count() != 1
            }) {
                return Err(no("spans:printed-limit"));
            }
            // CR 602.5: an activated ability's "Activate only ..." sentence
            // prints its restriction field, as the final sentence, exactly
            // when the field is present.
            if let ast::Ability::Activated(activated) = ability {
                let restricted = activated.restriction.is_some();
                let printed = |(a, b): &(usize, usize)| body[*a..*b].starts_with("Activate ");
                if limits.iter().filter(|limit| printed(limit)).count() != usize::from(restricted)
                    || (restricted && !limits.last().is_some_and(printed))
                {
                    return Err(no("spans:restriction"));
                }
            }
            let mut clauses: Vec<(usize, usize, Vec<String>)> = kept[..n]
                .iter()
                .enumerate()
                .map(|(i, (a, b))| (pos + a, pos + b, vec![format!("/effects/{i}")]))
                .chain(folded.into_iter().map(|(a, b, k)| (pos + a, pos + b, k)))
                .collect();
            clauses.sort_by_key(|c| c.0);
            segments.extend(clauses);
            segments.extend(
                limits
                    .into_iter()
                    .map(|(a, b)| (pos + a, pos + b, rest.clone())),
            );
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
        // CR 706.3a: one printed "<results> | <instruction>" line per row;
        // the results are the roll's table, checked here, and the
        // instruction the row's one sentence.
        if options.len() != rows.len() || rows.iter().any(|row| row.effects.len() != 1) {
            return Err(no("spans:table"));
        }
        let mut base = header.len() + 1;
        for (index, (line, row)) in options.iter().zip(rows).enumerate() {
            let (range, body) = line.split_once(" | ").ok_or_else(|| no("spans:table"))?;
            if !printed_dice_range(range, &row.range) {
                return Err(no("spans:table-range"));
            }
            add(
                base,
                base + range.len() + " |".len(),
                Owner::Fields(vec![roll.clone()]),
            );
            let start = base + range.len() + " | ".len();
            add(
                start,
                start + body.trim_end().len(),
                Owner::Fields(vec![format!("{pointer}/{index}/effects/0")]),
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

/// "It's still a land.": the restated types of an animated object.
fn restates_types(sentence: &str) -> bool {
    let Some(body) = sentence.strip_suffix('.') else {
        return false;
    };
    let card_type = body
        .strip_prefix("It's still a ")
        .or_else(|| body.strip_prefix("It's still an "))
        .or_else(|| body.strip_prefix("They're still ")?.strip_suffix('s'));
    card_type.is_some_and(|word| !word.is_empty() && word.bytes().all(|b| b.is_ascii_lowercase()))
}

/// "Round up/down each time.": sentence `i` has a half amount and every
/// half amount in it rounds that way.
fn rounds_each_time(ability: &ast::Ability, i: usize, sentence: &str) -> bool {
    let round = match sentence {
        "Round up each time." => "up",
        "Round down each time." => "down",
        _ => return false,
    };
    let within = format!("/effects/{i}/");
    let mut halves = BTreeSet::new();
    let mut rounds = BTreeMap::new();
    ability.visit_scalars(|path, value, place| {
        let Some((parent, key)) = path.rsplit_once('/') else {
            return;
        };
        if !matches!(place, ast::ScalarPlace::Member) || !path.starts_with(&within) {
            return;
        }
        match key {
            "amount" if value == "half" => {
                halves.insert(parent.to_owned());
            }
            "round" => {
                rounds.insert(parent.to_owned(), value);
            }
            _ => {}
        }
    });
    !halves.is_empty() && halves.iter().all(|half| rounds.get(half) == Some(&round))
}

/// "It has flying.", "They have "…"", "Its power is …": the restated
/// characteristics of a created token.
fn restates_token(sentence: &str) -> bool {
    sentence.starts_with("It has ")
        || sentence.starts_with("They have ")
        || sentence.starts_with("Its power ")
        || sentence.starts_with("Their power ")
}

/// "They have "…"": only quoted abilities.
fn quotes_only(sentence: &str) -> bool {
    fn tail(text: &str) -> Option<&str> {
        let (_, tail) = text.strip_prefix('"')?.split_once('"')?;
        Some(tail)
    }
    let Some(body) = sentence
        .strip_prefix("It has ")
        .or_else(|| sentence.strip_prefix("They have "))
    else {
        return false;
    };
    let Some(rest) = tail(body) else {
        return false;
    };
    let rest = if let Some(second) = rest.strip_prefix(" and ") {
        tail(second)
    } else {
        Some(rest)
    };
    matches!(rest, Some("" | "." | "\"" | ".\""))
}

/// Whether exactly one step adds card types to an object's own.
fn adds_types(sentence: &ast::Sentence) -> bool {
    sentence
        .steps
        .iter()
        .filter(|step| {
            let ast::Effect::ModifyCharacteristics(step) = step else {
                return false;
            };
            step.modifiers.iter().any(|modifier| {
                matches!(modifier, ast::ResolvingCharacteristicModifier::Types(types)
                if types.change.card_types.as_ref()
                    .is_some_and(|types| types.operation == ast::TypeChangeCardTypesOperation::Add))
            })
        })
        .count()
        == 1
}

/// The one step of a sentence that creates a token.
fn created_token(sentence: &ast::Sentence) -> Option<usize> {
    one_step(sentence, |step| matches!(step, ast::Effect::CreateToken(_)))
}

/// CR 707.10c: a trailing retarget sentence continues the copy, even
/// when that instruction ends the body of a delayed trigger.
fn optional_retarget(mut sentence: &ast::Sentence) -> bool {
    while let [ast::Effect::CreateDelayedTrigger(delayed)] = sentence.steps.as_slice() {
        let Some(last) = delayed.effects.last() else {
            return false;
        };
        sentence = last;
    }
    one_step(sentence, |step| {
        matches!(step, ast::Effect::CopyStackObject(copy)
        if copy.retarget.as_ref().is_some_and(|choice| {
            choice.optional.is_some() && matches!(choice.who.as_ref(), ast::PlayerRef::You(_))
        }))
    })
    .is_some()
}

/// The delayed trigger's own sentence `k` that is printed as the block's next
/// sentence: one that reads the decision of the sentence before it.
fn delayed_sentence(
    effects: &[ast::Sentence],
    i: usize,
    folded: usize,
) -> Option<(usize, usize, usize)> {
    let sentence = effects.get(i)?;
    let j = one_step(sentence, |step| {
        matches!(step, ast::Effect::CreateDelayedTrigger(_))
    })?;
    let ast::Effect::CreateDelayedTrigger(delayed) = &sentence.steps[j] else {
        return None;
    };
    let read = delayed.effects.get(1)?.condition.as_deref()?;
    (folded == 0
        && delayed.effects.len() == 2
        && super::super::control::decision_read(read).is_some())
    .then_some((i, j, 1))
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
