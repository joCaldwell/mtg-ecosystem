//! Ingest: the exact archived record, source and per-face parse, and the
//! printed evidence used to verify the source.
use super::*;

mod printed;
mod rows;
mod schema5;

/// CR 709.5a: the one shared type line an admitted Room prints on each half.
pub(crate) const ROOM_TYPE_LINE: &str = "Enchantment — Room";

pub(crate) use rows::{Line, archive_threads, fold_rows};
pub(crate) use schema5::{
    CurrentEvidence, Schema5Evidence, VerifiedRow, current_manifest, verify_current_fixture,
    verify_pinned_fixture,
};

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RecordSource {
    pub(crate) source_index: u32,
    pub(crate) oracle_identity: String,
    pub(crate) source_sha256: String,
    pub(crate) source: Box<RawValue>,
}

impl RecordSource {
    pub(crate) fn checked_json(
        &self,
        path: &str,
        hash_error: &str,
    ) -> Result<serde_json::Value, Failure> {
        if !self.hash_matches() {
            return Err(invalid(path, hash_error));
        }
        // The strict envelope decoder has checked keys in the raw payload.
        serde_json::from_str(self.source.get()).map_err(|e| invalid(path, e.to_string()))
    }

    pub(crate) fn hash_matches(&self) -> bool {
        sha256(self.source.get().as_bytes()) == self.source_sha256
    }
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ParseResult {
    #[serde(rename = "name")]
    _name: String,
    pub(crate) ok: bool,
    pub(crate) lines: Vec<SourceLine>,
    pub(crate) abilities: Box<RawValue>,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SourceLine {
    #[serde(skip)]
    pub(crate) recorded_costs: std::collections::BTreeMap<String, std::ops::Range<usize>>,
    /// CR 608.2c: each AST node's printed start in `text`, from the
    /// verified printed evidence (`None`: unlocated); empty without it.
    #[serde(skip)]
    pub(crate) node_starts: std::collections::BTreeMap<String, Option<usize>>,
    /// Each recorded node's printed end in `text` (CR 603.7, 113.10 clause spans).
    #[serde(skip)]
    pub(crate) node_ends: std::collections::BTreeMap<String, usize>,
    /// CR 207.2: the block's removed reminder texts, as printed.
    #[serde(skip)]
    pub(crate) reminders: Vec<String>,
    /// CR 201.5c: each self-name and pronoun edit in `text`, by its range
    /// there, with its printed spelling; in order, empty without evidence.
    #[serde(skip)]
    pub(crate) printed_names: Vec<(std::ops::Range<usize>, String)>,
    pub(crate) text: String,
    pub(crate) ok: bool,
    pub(crate) ability: serde_json::Value,
}

impl ParseResult {
    /// This parse with other lines and their aggregate.
    pub(crate) fn with(&self, lines: Vec<SourceLine>, abilities: Box<RawValue>) -> Self {
        Self {
            _name: self._name.clone(),
            ok: self.ok,
            lines,
            abilities,
        }
    }
}

impl SourceLine {
    /// CR 201.5, 201.5c: `range` of `text` as printed, its self-name and
    /// pronoun edits undone; `None` when an edit straddles the range.
    pub(crate) fn printed(&self, range: std::ops::Range<usize>) -> Option<String> {
        let mut out = String::with_capacity(range.len());
        let mut at = range.start;
        for (edit, spelling) in &self.printed_names {
            if edit.end <= range.start || range.end <= edit.start {
                continue;
            }
            if edit.start < range.start || range.end < edit.end {
                return None;
            }
            out.push_str(self.text.get(at..edit.start)?);
            out.push_str(spelling);
            at = edit.end;
        }
        out.push_str(self.text.get(at..range.end)?);
        Some(out)
    }
}

// Unconsumed Scryfall metadata stays in the original RawValue. Additional
// metadata is allowed; every consumed field is typed and validated. Field
// meanings: https://scryfall.com/docs/api/cards
#[derive(Deserialize)]
pub(crate) struct Source {
    pub(crate) id: String,
    name: String,
    layout: String,
    pub(crate) color_identity: Vec<Color>,
    colors: Option<Vec<Color>>,
    /// Absent and empty stay distinct; a present list must be strings.
    #[serde(default, deserialize_with = "present_keywords")]
    keywords: Option<Vec<String>>,
    loyalty: Option<serde_json::Value>,
    defense: Option<serde_json::Value>,
}

fn present_keywords<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Vec<String>>, D::Error> {
    Vec::<String>::deserialize(deserializer).map(Some)
}

impl Source {
    pub(crate) fn is_leveler(&self) -> bool {
        self.layout == "leveler"
    }

    /// Scryfall's `keywords` list, or `None` when the source omits it.
    pub(crate) fn keywords(&self) -> Option<&[String]> {
        self.keywords.as_deref()
    }
}

#[derive(Clone, Deserialize)]
pub(crate) struct SourceFace {
    pub(crate) name: String,
    pub(crate) oracle_text: String,
    pub(crate) mana_cost: String,
    pub(crate) type_line: String,
    /// Split and adventurer parts derive colors from their mana costs.
    pub(crate) colors: Option<Vec<Color>>,
    pub(crate) power: Option<String>,
    pub(crate) toughness: Option<String>,
    pub(crate) loyalty: Option<String>,
    defense: Option<serde_json::Value>,
    color_indicator: Option<Vec<Color>>,
}

pub(crate) fn mana_cost(text: &str) -> Result<ManaCost, Failure> {
    let mut cost = ManaCost {
        generic: Quantity::zero(),
        colored: vec![],
    };
    let mut rest = text;
    while !rest.is_empty() {
        let token = rest
            .strip_prefix('{')
            .and_then(|s| s.split_once('}'))
            .ok_or_else(|| invalid("source.mana_cost", "malformed mana symbol"))?;
        match token.0 {
            "W" => cost.colored.push(Color::W),
            "U" => cost.colored.push(Color::U),
            "B" => cost.colored.push(Color::B),
            "R" => cost.colored.push(Color::R),
            "G" => cost.colored.push(Color::G),
            "C" => cost.colored.push(Color::C),
            digits if !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) => {
                let q: Quantity = digits.parse().map_err(|e| invalid("source.mana_cost", e))?;
                cost.generic.add(&q);
            }
            _ => {
                return Err(unsupported(
                    "source.mana_cost",
                    "variable/hybrid/Phyrexian/special mana is not supported",
                ));
            }
        }
        rest = token.1;
    }
    Ok(cost)
}

/// The mana symbols of one printed activation cost (CR 107.3, 107.4e-f,
/// 602.1a): its fixed symbols, its ordered two-color hybrid and
/// single-color Phyrexian symbols, and how many `{X}` symbols it begins with.
pub(crate) struct ActivationMana {
    pub(crate) base: ManaCost,
    pub(crate) hybrid: Vec<ColorHybridSymbol>,
    pub(crate) x: u8,
}

/// CR 107.3, 107.3i, 107.4e-f, 602.2b: each parser symbol is one complete
/// mana symbol. Leading X symbols and two-color hybrid or single-color Phyrexian
/// symbols are announced; any other special symbol rejects.
pub(crate) fn activation_mana(symbols: &[String], field: &str) -> Result<ActivationMana, Failure> {
    if symbols.is_empty()
        || symbols
            .iter()
            .any(|s| s.is_empty() || s.contains(['{', '}']))
    {
        return Err(unsupported(field, "invalid mana-cost symbol"));
    }
    let leading = symbols.iter().take_while(|s| *s == "X").count();
    let x = u8::try_from(leading).map_err(|_| unsupported(field, "invalid mana-cost symbol"))?;
    let rest = &symbols[leading..];
    if rest.iter().any(|s| s == "X") {
        return Err(unsupported("source.mana_cost", "repeated or trailing X"));
    }
    let text: String = rest.iter().map(|s| format!("{{{s}}}")).collect();
    let (base, hybrid) = if text.contains('/') {
        color_hybrid_cost(&text).ok_or_else(|| {
            unsupported(
                "source.mana_cost",
                "variable/hybrid/Phyrexian/special mana is not supported",
            )
        })?
    } else {
        (mana_cost(&text)?, vec![])
    };
    Ok(ActivationMana { base, hybrid, x })
}

pub(crate) struct CardSource {
    pub(crate) layout: FaceLayout,
    pub(crate) record: RecordSource,
    pub(crate) source: Source,
    pub(crate) faces: Vec<(SourceFace, ParseResult)>,
    pub(crate) ast_sha256: String,
    pub(crate) verified_faces: bool,
    /// CR 709.5: a split card whose halves share an Enchantment — Room type
    /// line. Kept apart from `faces`, which composition takes.
    room: bool,
}

impl CardSource {
    /// The card's printed colors (Scryfall's top-level `colors`).
    pub(crate) fn printed_colors(&self) -> Option<&[Color]> {
        self.source.colors.as_deref()
    }

    /// CR 709.5: a split card whose halves share an Enchantment — Room type line.
    pub(crate) fn is_room(&self) -> bool {
        self.room
    }
}

fn incomplete_parse() -> Failure {
    unsupported("status", "complete-card parsing is required")
}

/// CR 712.3, 712.6, 716.2: each face of a double-faced card, and each part
/// of an adventurer, is an independent printed set of characteristics.
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
pub(crate) fn read_card(row: &VerifiedRow) -> Result<CardSource, Failure> {
    if row.exclusion.is_some() {
        return Err(invalid("printed.P1", "excluded record has no parse"));
    }
    if row.faces.iter().any(Option::is_none) {
        return Err(incomplete_parse());
    }
    let record = &row.origin;
    let shape = &row.source;
    let parsed = row.ast_sha256.is_some();
    let expected_ast = &row.ast_sha256;
    let source = Source::deserialize(shape).map_err(|e| invalid("source", e.to_string()))?;
    if source.id.is_empty() || source.name.is_empty() {
        return Err(invalid("source", "missing or mismatched card identity"));
    }
    let layout = match source.layout.as_str() {
        "normal" | "saga" | "class" | "leveler" | "mutate" => FaceLayout::Single,
        "modal_dfc" => FaceLayout::ModalDoubleFaced,
        "transform" => FaceLayout::Transforming,
        "adventure" => FaceLayout::Adventurer,
        "prepare" => FaceLayout::Preparation,
        "split" => FaceLayout::Split,
        layout => return Err(unsupported("source.layout", format!("layout:{layout}"))),
    };
    let printed: Vec<SourceFace> = match (
        layout,
        shape.get("card_faces").filter(|faces| !faces.is_null()),
    ) {
        _ if (layout != FaceLayout::Single && source.loyalty.is_some())
            || source.defense.is_some() =>
        {
            return Err(unsupported(
                "source.layout",
                "unsupported normal or two-part face shell",
            ));
        }
        (FaceLayout::Single, None) => {
            vec![SourceFace::deserialize(shape).map_err(|e| invalid("source", e.to_string()))?]
        }
        (FaceLayout::Single, Some(_)) | (_, None) => {
            return Err(unsupported(
                "source.layout",
                "unsupported normal or two-part face shell",
            ));
        }
        (_, Some(faces)) => {
            if layout == FaceLayout::Split && row.faces.len() != 2 {
                return Err(unsupported(
                    "source.card_faces",
                    "expected two split halves",
                ));
            }
            let faces = <[SourceFace; 2]>::deserialize(faces)
                .map_err(|e| invalid("source.card_faces", e.to_string()))?;
            // CR 709.5, 709.5a: a Room's halves share one Enchantment — Room
            // type line; any other Room shell is refused.
            if layout == FaceLayout::Split
                && faces
                    .iter()
                    .any(|f| f.type_line.split_whitespace().any(|t| t == "Room"))
                && !faces.iter().all(|f| f.type_line == ROOM_TYPE_LINE)
            {
                return Err(unsupported("source.type_line", "subtype:Room"));
            }
            if source.name != format!("{} // {}", faces[0].name, faces[1].name) {
                return Err(invalid(
                    "source.name",
                    "card name does not match its printed parts",
                ));
            }
            // CR 709.4b, 716.2, 723.2, 202.2: split and inset parts have no color indicator,
            // and each part's colors follow its own mana cost; double-faced
            // faces print their colors (CR 712.6).
            let colors_from_cost = matches!(
                layout,
                FaceLayout::Adventurer | FaceLayout::Preparation | FaceLayout::Split
            );
            if faces.iter().any(|face| {
                face.colors.is_some() == colors_from_cost
                    || (colors_from_cost && face.color_indicator.is_some())
            }) || (colors_from_cost && source.colors.is_none())
            {
                return Err(unsupported(
                    "source.face",
                    "unsupported part colors or color indicator",
                ));
            }
            faces.into()
        }
    };
    // CR 715.1a, 715.3b: additional types are independent of chapters.
    // Read ahead needs a separate entry choice.
    for face in &printed {
        let (_, subtypes) = face.type_line.split_once(" — ").unwrap_or(("", ""));
        if !subtypes.split_whitespace().any(|s| s == "Saga") {
            continue;
        }
        if !matches!(
            layout,
            FaceLayout::Single | FaceLayout::Transforming | FaceLayout::ModalDoubleFaced
        ) {
            return Err(unsupported("source.layout", "layout:multiface_saga"));
        }
        if face.oracle_text.lines().any(|line| {
            line.eq_ignore_ascii_case("Read ahead")
                || line.to_ascii_lowercase().starts_with("read ahead (")
        }) {
            return Err(unsupported("source.keywords", "keyword:read_ahead"));
        }
    }
    if !parsed {
        return Err(incomplete_parse());
    }
    let ast_sha256 = expected_ast
        .clone()
        .ok_or_else(|| invalid("astSha256", "missing successful AST hash"))?;
    let mut faces = Vec::with_capacity(printed.len());
    for (index, source) in printed.into_iter().enumerate() {
        if (source.loyalty.is_some()
            && !matches!(
                layout,
                FaceLayout::Single | FaceLayout::Transforming | FaceLayout::ModalDoubleFaced
            ))
            || source.defense.is_some()
            || source.color_indicator.as_ref().is_some_and(|colors| {
                colors.is_empty()
                    || colors
                        .iter()
                        .any(|c| !source.colors.as_ref().is_some_and(|all| all.contains(c)))
            })
        {
            return Err(unsupported(
                "source.face",
                "loyalty, defense or inconsistent color indicator",
            ));
        }
        let result = row.faces[index]
            .as_ref()
            .ok_or_else(incomplete_parse)?
            .complete()?;
        faces.push((source, result));
    }
    let room = layout == FaceLayout::Split
        && faces.len() == 2
        && faces
            .iter()
            .all(|(face, _)| face.type_line == ROOM_TYPE_LINE);
    Ok(CardSource {
        room,
        layout,
        record: record.clone(),
        source,
        faces,
        ast_sha256,
        verified_faces: true,
    })
}
