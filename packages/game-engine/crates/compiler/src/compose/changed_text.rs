//! CR 612.1, 702.96a-c, 702.148a-b: overload and cleave change the text of
//! the spell cast for their cost. The card is lowered once with each text,
//! as if it were printed, and the changed program is what the option makes
//! the spell do.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use serde_json::{Value, json};
use std::ops::Range;

type Face = (SourceFace, ParseResult);

/// The printed and the changed text of a card with one of these keywords,
/// and the AST its record carries.
pub(super) struct Texts {
    pub keyword: CastKeyword,
    pub recorded: String,
    pub printed: Vec<Face>,
    pub changed: Vec<Face>,
}

fn refuse(keyword: CastKeyword) -> Failure {
    unsupported(
        "keyword",
        format!("keyword:{}:target-text-change", keyword.wire_name()),
    )
}

pub(super) fn texts(faces: &[Face]) -> Result<Option<Texts>, Failure> {
    let has = |name: &str| {
        (faces.iter().flat_map(|(_, face)| &face.lines)).any(|line| {
            (line.ability["keywords"].as_array().into_iter().flatten())
                .any(|one| one["keyword"] == name)
        })
    };
    let (keyword, printed, change): (_, _, fn(&SourceLine) -> Option<SourceLine>) =
        if has("overload") {
            (CastKeyword::Overload, faces.to_vec(), each_target)
        } else if has("cleave") {
            let printed = edited(faces, unbracketed);
            let printed = printed.ok_or_else(|| refuse(CastKeyword::Cleave))?;
            (CastKeyword::Cleave, printed, without_brackets)
        } else {
            return Ok(None);
        };
    let [(_, face)] = faces else {
        return Err(refuse(keyword));
    };
    let changed = edited(faces, change).ok_or_else(|| refuse(keyword))?;
    Ok(Some(Texts {
        keyword,
        recorded: face.abilities.get().to_owned(),
        printed,
        changed,
    }))
}

/// The option's program is the changed text's; the texts may differ in
/// nothing else a definition carries.
pub(super) fn join(
    keyword: CastKeyword,
    recorded: String,
    mut printed: Definition,
    mut changed: Definition,
) -> Result<Definition, Failure> {
    let spell = std::mem::replace(&mut changed.spell, printed.spell.clone());
    changed.source_labels = printed.source_labels.clone();
    changed.capabilities = printed.capabilities.clone();
    changed.provenance = printed.provenance.clone();
    if changed != printed {
        return Err(refuse(keyword));
    }
    let option = (printed.cast_options.iter_mut()).find(|option| option.keyword == Some(keyword));
    let (Some(option), Some(spell)) = (option, spell) else {
        return Err(refuse(keyword));
    };
    printed.provenance.abilities_json = recorded;
    option.becomes = Some(CastForm::Program(Box::new(spell)));
    printed.capabilities = printed.requirements();
    Ok(printed)
}

fn edited(faces: &[Face], edit: fn(&SourceLine) -> Option<SourceLine>) -> Option<Vec<Face>> {
    (faces.iter())
        .map(|(source, face)| {
            let lines = face.lines.iter().map(edit).collect::<Option<Vec<_>>>()?;
            let abilities: Vec<_> = lines.iter().map(|line| &line.ability).collect();
            let abilities = serde_json::value::to_raw_value(&abilities).ok()?;
            Some((source.clone(), face.with(lines, abilities)))
        })
        .collect()
}

/// `line` with each byte range of its text replaced, in order, and `ability`
/// as its AST. Evidence printed inside a replaced range is dropped.
fn rewritten(line: &SourceLine, edits: &[(Range<usize>, &str)], ability: Value) -> SourceLine {
    let moved = |at: usize| {
        (edits.iter().filter(|(range, _)| range.end <= at))
            .fold(at, |at, (range, text)| at + text.len() - range.len())
    };
    let kept = |range: &Range<usize>| {
        !(edits.iter()).any(|(edit, _)| edit.start < range.end && range.start < edit.end)
    };
    let mut line = SourceLine {
        ability,
        ..line.clone()
    };
    for at in line.node_starts.values_mut().flatten() {
        // A node can begin at the replaced word itself.
        let edit = edits.iter().find(|(range, _)| range.contains(at));
        *at = edit.map_or(moved(*at), |(range, _)| moved(range.start));
    }
    for at in line.node_ends.values_mut() {
        *at = moved(*at);
    }
    line.stops = (line.stops.iter())
        .filter(|(at, _)| kept(&(**at - 1..**at)))
        .map(|(at, owner)| (moved(*at), owner.clone()))
        .collect();
    line.recorded_costs.retain(|_, range| kept(range));
    line.printed_names.retain(|(range, _)| kept(range));
    for range in (line.recorded_costs.values_mut())
        .chain(line.printed_names.iter_mut().map(|(range, _)| range))
    {
        *range = moved(range.start)..moved(range.end);
    }
    for (range, text) in edits.iter().rev() {
        line.text.replace_range(range.clone(), text);
    }
    line
}

/// CR 702.148a: the brackets of a cleave card, which its printed text says
/// without them.
fn brackets(line: &SourceLine) -> Vec<Range<usize>> {
    (line.text.match_indices('['))
        .filter_map(|(start, _)| Some(start..start + line.text[start..].find(']')? + 1))
        .collect()
}

fn unbracketed(line: &SourceLine) -> Option<SourceLine> {
    let mut ability = line.ability.clone();
    if let Some(fields) = ability.as_object_mut() {
        fields.remove("cleaved");
    }
    let edits: Vec<_> = (brackets(line).into_iter())
        .flat_map(|range| [range.start..range.start + 1, range.end - 1..range.end])
        .map(|range| (range, ""))
        .collect();
    Some(rewritten(line, &edits, ability))
}

/// CR 702.148b: the text without its bracketed words, each with one of the
/// spaces around it.
fn without_brackets(line: &SourceLine) -> Option<SourceLine> {
    let mut ability = line.ability.clone();
    let cleaved = ability.as_object_mut()?.remove("cleaved");
    let brackets = brackets(line);
    if cleaved.is_some() == brackets.is_empty() {
        return None;
    }
    let Some(cleaved) = cleaved else {
        return Some(line.clone());
    };
    ability["effects"] = cleaved;
    let edits: Vec<_> = (brackets.into_iter())
        .map(|range| match range.start.checked_sub(1) {
            Some(space) if line.text.as_bytes()[space] == b' ' => space..range.end,
            _ => range.start..(range.end + 1).min(line.text.len()),
        })
        .map(|range| (range, ""))
        .collect();
    let mut line = rewritten(line, &edits, ability);
    // The evidence locates the bracketed text's nodes.
    line.node_starts = cleaved_nodes(&line.node_starts);
    line.node_ends = cleaved_nodes(&line.node_ends);
    line.stops = renumbered(line.stops);
    Some(line)
}

/// The stops left once whole sentences went, each at its sentence's new place.
fn renumbered(stops: BTreeMap<usize, String>) -> BTreeMap<usize, String> {
    let mut sentences: Vec<String> = vec![];
    (stops.into_iter())
        .map(|(at, owner)| {
            let Some(path) = owner.strip_prefix("/effects/") else {
                return (at, owner);
            };
            let (sentence, below) = path.split_at(path.find('/').unwrap_or(path.len()));
            let index =
                (sentences.iter().position(|known| known == sentence)).unwrap_or_else(|| {
                    sentences.push(sentence.to_owned());
                    sentences.len() - 1
                });
            (at, format!("/effects/{index}{below}"))
        })
        .collect()
}

fn cleaved_nodes<T: Clone>(nodes: &BTreeMap<String, T>) -> BTreeMap<String, T> {
    (nodes.iter())
        .filter_map(|(path, at)| match path.strip_prefix("/cleaved") {
            Some(rest) => Some((format!("/effects{rest}"), at.clone())),
            None if path.starts_with("/effects") => None,
            None => Some((path.clone(), at.clone())),
        })
        .collect()
}

/// CR 702.96a: "replacing all instances of the word 'target' with the word
/// 'each'".
fn each_target(line: &SourceLine) -> Option<SourceLine> {
    let mut ability = line.ability.clone();
    let mut chosen = BTreeSet::new();
    each(&mut ability, &mut chosen)?;
    let words = [("target", "each"), ("Target", "Each")];
    let mut edits: Vec<_> = (words.into_iter())
        .flat_map(|(word, each)| {
            (line.text.match_indices(word)).map(move |(at, _)| (at..at + word.len(), each))
        })
        .collect();
    edits.sort_by_key(|(range, _)| range.start);
    // One selection is one printed "target"; "targets" and "any target" say
    // something "each" does not.
    if edits.len() != chosen.len() || line.text.contains("targets") {
        return None;
    }
    Some(rewritten(line, &edits, ability))
}

/// The AST of the same words with "each" for "target", collecting the
/// selections it replaced.
fn each(node: &mut Value, chosen: &mut BTreeSet<String>) -> Option<()> {
    match node {
        Value::Array(items) => items.iter_mut().try_for_each(|item| each(item, chosen))?,
        Value::Object(fields) => {
            for value in fields.values_mut() {
                each(value, chosen)?;
            }
            let Some(selection) = fields.remove("selectionId") else {
                return Some(());
            };
            chosen.insert(selection.as_str()?.to_owned());
            if fields.get("ref").is_some_and(|kind| kind == "target") {
                if fields.remove("count") != Some(json!({ "amount": "fixed", "value": 1 }))
                    || fields.len() != 2
                    || !fields.contains_key("filter")
                {
                    return None;
                }
                fields.insert("ref".into(), json!("each"));
            } else {
                let players = match fields.get("player")?.as_str()? {
                    "target-player" => "each-player",
                    "target-opponent" => "each-opponent",
                    _ => return None,
                };
                if fields.len() != 1 {
                    return None;
                }
                fields.insert("player".into(), json!(players));
            }
        }
        _ => {}
    }
    Some(())
}
