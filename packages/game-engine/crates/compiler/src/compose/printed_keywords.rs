//! Rust account of vanilla and parameterless-keyword cards.
//!
//! **Supported.** A single face whose printed blocks are all keyword lines
//! of parameterless keywords (the [`keywords`] table: CR 702.2–
//! 702.21, 702.28, 702.31, 702.36, 702.118), with no ability word, or that
//! prints no blocks at all (a vanilla card, CR 207.2c leaves reminder text
//! to normalization).
//!
//! **Proof.** From the exact printed text, on R5 and R6 alike: each line
//! spells exactly its block's keywords, in order, separated by ", " or by
//! "; " (as the frozen Oracle text prints Giant Solifuge's "Trample; haste;
//! shroud" and Shu General's "Vigilance; horsemanship"), the first capitalized
//! (CR 702.1a). A keyword line names no object or player, so its account has
//! no reference and no step, and its one span is the whole line.
//!
//! **Use.** Composition takes this account in place of the archive's
//! resolution and never reads the binder for a claimed card. A claimed card
//! whose text differs from its keywords rejects; it never falls back.
use super::*;
use serde_json::json;

/// The account Rust proves for `card`, if it claims the card.
pub(super) fn account(
    archive: &AcceptedArchive,
    card: &CardSource,
) -> Result<Option<resolution::Resolution>, Failure> {
    let (ArchiveCut::R5 | ArchiveCut::R6) = archive.cut else {
        return Ok(None);
    };
    let [(_, face)] = card.faces.as_slice() else {
        return Ok(None);
    };
    let Ok(abilities) = decode::<Vec<ast::Ability>>(face.abilities.get(), "abilities") else {
        return Ok(None);
    };
    let mut printed = Vec::with_capacity(abilities.len());
    for ability in &abilities {
        let ast::Ability::Keywords(block) = ability else {
            return Ok(None);
        };
        let ast::AbilityKeywords {
            ability_word: None,
            keywords,
        } = &**block
        else {
            return Ok(None);
        };
        let mut names = Vec::with_capacity(keywords.len());
        for keyword in keywords {
            let ast::KeywordInstance {
                keyword,
                cost: None,
                cost_modifications: None,
                restriction: None,
                amount: None,
                bindings: None,
                variable_constraints: None,
                from: None,
                filter: None,
                materials: None,
                companion: None,
                paired_with: None,
                enchant_player: None,
                prototype: None,
                additional_costs: None,
                gift: None,
            } = keyword
            else {
                return Ok(None);
            };
            if !keywords::is_parameterless(keyword) {
                return Ok(None);
            }
            names.push(keyword.as_str());
        }
        printed.push(names);
    }
    if face.lines.len() != printed.len() {
        return Err(invalid("lines", "unaccounted archived ability block"));
    }
    let mut blocks = Vec::with_capacity(printed.len());
    for (line, names) in face.lines.iter().zip(&printed) {
        if !spells(&line.text, names) {
            return Err(unsupported(
                "compose.printed_keywords",
                "printed keyword line differs from its keywords",
            ));
        }
        blocks.push(json!({
            "refs": [],
            "steps": [],
            "spans": {"certificate": {
                "bytes": line.text.len(),
                "segments": [{"start": 0, "end": line.text.len(), "fields": [""]}],
            }},
            "engineFeatures": [],
            "residuals": [],
        }));
    }
    let account = json!({
        "artifactKind": "oracle-resolution",
        "schemaVersion": 1,
        "faces": [{"sourceFaceIndex": 0, "blocks": blocks}],
        "residuals": [],
        "complete": true,
    });
    crate::reference_trace::record_proved_account(|| account.clone());
    let account = serde_json::from_value(account)
        .map_err(|e| invalid("compose.printed_keywords", e.to_string()))?;
    Ok(Some(resolution::Resolution::proved(account)))
}

/// CR 702.1a: `text` lists exactly `names`, in order, with one separator.
fn spells(text: &str, names: &[&str]) -> bool {
    let Some((first, rest)) = names.split_first() else {
        return false;
    };
    let mut capitalized = first.to_string();
    if let Some(initial) = capitalized.get_mut(0..1) {
        initial.make_ascii_uppercase();
    }
    [", ", "; "].iter().any(|separator| {
        let mut expected = capitalized.clone();
        for name in rest {
            expected.push_str(separator);
            expected.push_str(name);
        }
        text == expected
    })
}

#[cfg(test)]
mod tests {
    use super::spells;

    #[test]
    fn a_keyword_line_spells_its_keywords_in_order_with_one_separator() {
        assert!(spells("Flying", &["flying"]));
        assert!(spells("Flying, first strike", &["flying", "first strike"]));
        assert!(spells(
            "Trample; haste; shroud",
            &["trample", "haste", "shroud"]
        ));
        assert!(!spells("First strike, flying", &["flying", "first strike"]));
        assert!(!spells(
            "Flying, haste; shroud",
            &["flying", "haste", "shroud"]
        ));
        assert!(!spells("flying", &["flying"]));
        assert!(!spells(
            "Flying (This creature can't be blocked.)",
            &["flying"]
        ));
        assert!(!spells("", &[]));
    }
}
