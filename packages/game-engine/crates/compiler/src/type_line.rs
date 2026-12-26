//! CR 205.1, 205.2, 205.3, 205.4: type-line components are independent.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
pub(crate) struct ParsedTypes {
    pub kind: CardKind,
    pub additional_types: Vec<CardKind>,
    pub basic: bool,
    pub legendary: bool,
    pub snow: bool,
    pub subtypes: Vec<String>,
}
/// `adventure`: the line belongs to an adventurer's inset part, whose only
/// admitted subtype is Adventure on an instant or sorcery (CR 716.2).
/// `room` admits the Room subtype on a Room's halves (CR 709.5).
pub(super) fn parse(line: &str, adventure: bool, room: bool) -> Result<ParsedTypes, Failure> {
    let (head, tail) = line.split_once(" — ").unwrap_or((line, ""));
    let mut types = BTreeSet::new();
    let mut supertypes = BTreeSet::new();
    for word in head.split_whitespace() {
        let kind = match word {
            "Basic" | "Legendary" | "Snow" => {
                if !supertypes.insert(word) {
                    return Err(invalid("source.type_line", "duplicate supertype"));
                }
                continue;
            }
            "World" => return Err(unsupported("source.type_line.supertype", word)),
            "Kindred" => CardKind::Kindred,
            "Artifact" => CardKind::Artifact,
            "Creature" => CardKind::Creature,
            "Enchantment" => CardKind::Enchantment,
            "Land" => CardKind::Land,
            "Instant" => CardKind::Instant,
            "Sorcery" => CardKind::Sorcery,
            "Planeswalker" => CardKind::Planeswalker,
            _ => return Err(unsupported("source.type_line.card_type", word)),
        };
        if !types.insert(kind) {
            return Err(invalid("source.type_line", "duplicate card type"));
        }
    }
    let kind = [
        CardKind::Creature,
        CardKind::Land,
        CardKind::Artifact,
        CardKind::Enchantment,
        CardKind::Instant,
        CardKind::Sorcery,
        CardKind::Planeswalker,
    ]
    .into_iter()
    .find(|k| types.contains(k))
    .ok_or_else(|| invalid("source.type_line", "missing card type"))?;
    // CR 308.1: Kindred is always additional. Its other type selects
    // the ordinary spell or permanent program.
    if types.contains(&CardKind::Kindred) {
        if types.len() != 2 || !kind.accepts_kindred() {
            return Err(unsupported(
                "source.type_line",
                "unsupported kindred combination",
            ));
        }
    } else if (types.len() > 1
        && (types.contains(&CardKind::Instant) || types.contains(&CardKind::Sorcery)))
        || (types.len() > 1 && types.contains(&CardKind::Planeswalker))
        || (types.contains(&CardKind::Creature) && types.contains(&CardKind::Land))
    {
        return Err(unsupported(
            "source.type_line",
            "unsupported type combination",
        ));
    }
    if supertypes.contains("Basic") && kind != CardKind::Land {
        return Err(invalid("source.type_line", "basic requires land"));
    }
    if adventure && (tail != "Adventure" || !matches!(kind, CardKind::Instant | CardKind::Sorcery))
    {
        return Err(unsupported(
            "source.type_line.subtypes",
            "adventure part requires an instant or sorcery Adventure",
        ));
    }
    // CR 205.3m: "Time Lord" is the one subtype of two words.
    let mut subtypes: Vec<String> = Vec::new();
    for word in tail.split_whitespace() {
        match subtypes.last_mut() {
            Some(last) if last == "Time" && word == "Lord" => last.push_str(" Lord"),
            _ => subtypes.push(word.to_owned()),
        }
    }
    for subtype in subtypes.iter().map(String::as_str) {
        if unsupported_rules_subtype(subtype)
            && !adventure
            && !matches!(subtype, "Saga" | "Class" | "Case" | "Spacecraft")
            && !(room && subtype == "Room")
        {
            return Err(unsupported(
                "source.type_line.subtypes",
                format!("subtype:{}", subtype.to_lowercase()),
            ));
        }
    }
    types.remove(&kind);
    Ok(ParsedTypes {
        kind,
        additional_types: types.into_iter().collect(),
        basic: supertypes.contains("Basic"),
        legendary: supertypes.contains("Legendary"),
        snow: supertypes.contains("Snow"),
        subtypes,
    })
}
