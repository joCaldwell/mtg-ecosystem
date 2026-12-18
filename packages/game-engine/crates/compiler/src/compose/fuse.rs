//! Fuse (CR 702.102, 709.4d): a split card with fuse cast from its owner's
//! hand may be cast as both halves, one fused split spell. Its definition is
//! the left half's lowered spell continued by the right half's blocks in the
//! same lowering, so targets, step results and bound variables number once
//! (CR 601.2c, 702.102d).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

/// The lowered left half a fused lowering of the right half continues.
pub(super) struct Seed<'a> {
    pub(super) left: &'a Definition,
    pub(super) lines: &'a [SourceLine],
    pub(super) typed: &'a [ast::Ability],
}

/// CR 601.2c, 702.102d: each half's parser numbers its own target
/// occurrences, so the right half's are renamed before it lowers into the
/// fused program; nothing compiled is rewritten.
pub(super) fn right_occurrences(typed: &mut [ast::Ability]) -> Result<(), Failure> {
    fn rename(value: &mut serde_json::Value) {
        match value {
            serde_json::Value::Object(fields) => {
                for (key, field) in fields {
                    match field {
                        serde_json::Value::String(id) if key == "selectionId" => {
                            *id = format!("fused-right:{id}");
                        }
                        _ => rename(field),
                    }
                }
            }
            serde_json::Value::Array(items) => items.iter_mut().for_each(rename),
            _ => {}
        }
    }
    for ability in typed {
        let mut value = serde_json::to_value(&*ability)
            .map_err(|_| invalid("fuse", "right half AST does not serialize"))?;
        rename(&mut value);
        *ability = serde_json::from_value(value)
            .map_err(|_| invalid("fuse", "right half AST does not round-trip"))?;
    }
    Ok(())
}

impl Seed<'_> {
    /// The right half's blocks are labelled after the left half's.
    pub(super) fn blocks(&self) -> usize {
        self.lines.len()
    }

    /// The right half's shell continues the left half's program and labels.
    /// CR 702.102b, 304.1, 307.1: the fused spell is a sorcery if either
    /// half is.
    pub(super) fn start(
        &self,
        definition: &mut Definition,
        labels: &mut SourceLabels,
    ) -> Result<(), Failure> {
        let (Some(left), Some(right), Some(printed)) = (
            self.left.spell.as_ref(),
            definition.spell.as_ref(),
            self.left.source_labels.as_ref(),
        ) else {
            return Err(invalid("fuse", "half without a spell program"));
        };
        let mut program = left.clone();
        if right.timing == SpellTiming::MainPhase {
            program.timing = SpellTiming::MainPhase;
        }
        definition.spell = Some(program);
        labels.text = format!("{}\n{}", printed.text, labels.text);
        labels.blocks.splice(0..0, printed.blocks.iter().cloned());
        Ok(())
    }

    /// The fused labels' clauses, read over both halves' printed blocks.
    pub(super) fn clauses(
        &self,
        definition: &Definition,
        labels: &SourceLabels,
        lines: &[SourceLine],
        typed: &[ast::Ability],
    ) -> Vec<SourceClause> {
        let lines: Vec<_> = self.lines.iter().chain(lines).cloned().collect();
        let typed: Vec<_> = self.typed.iter().chain(typed).cloned().collect();
        clauses::clauses(definition, labels, &lines, &typed)
    }
}

/// Whether the card prints Fuse (CR 702.102a).
pub(super) fn printed(card: &CardSource) -> bool {
    card.layout == FaceLayout::Split
        && card
            .source
            .keywords()
            .into_iter()
            .flatten()
            .any(|k| k == "Fuse")
}

/// The halves a fused program can join, each refused by name: modes,
/// additional costs, X, a permanent type, a second single-occurrence target
/// count or division, or any ability beyond the spell itself.
pub(super) fn admitted(left: &Definition, right: &Definition) -> Result<(), Failure> {
    let refuse = |code: &str| Err(unsupported("keyword", format!("fuse:{code}")));
    let halves = [left, right];
    let programs: Vec<&SpellProgram> = halves.iter().filter_map(|h| h.spell.as_ref()).collect();
    if halves.iter().any(|h| {
        !matches!(
            h.characteristics.kind,
            CardKind::Instant | CardKind::Sorcery
        )
    }) || programs.len() != 2
    {
        return refuse("permanent");
    }
    if halves.iter().any(|h| h.modal_spell.is_some()) {
        return refuse("modal");
    }
    if programs
        .iter()
        .any(|p| !p.additional_costs.is_empty() || !p.optional_additional_costs.is_empty())
    {
        return refuse("additional-cost");
    }
    if halves.iter().any(|h| h.cost_announces_x()) {
        return refuse("x");
    }
    if programs.iter().all(|p| p.variable_target_count.is_some()) {
        return refuse("variable-target-count");
    }
    if programs.iter().all(|p| p.division.is_some()) {
        return refuse("division");
    }
    if halves.iter().any(|h| {
        !h.activated.is_empty()
            || !h.triggered.is_empty()
            || !h.static_abilities.is_empty()
            || !h.mana_abilities.is_empty()
            || !h.keywords.is_empty()
            || !h.protection_qualities.is_empty()
            || h.alternative_cost.is_some()
            || h.alternative_spell.is_some()
            || h.flashback.is_some()
            || !h.graveyard_costs.is_empty()
            || h.retrace
            || h.aftermath
            || h.escape.is_some()
            || h.rebound.is_some()
            || h.delve
            || h.convoke
            || h.improvise
            || h.face_down.is_some()
            || h.opening_hand_action.is_some()
            || h.hand_exile.is_some()
    }) {
        return refuse("half-ability");
    }
    Ok(())
}

/// CR 702.102b, 709.4, 709.4a: the fused definition has the card's combined
/// characteristics and both names; it has no source text of its own.
pub(super) fn finish(root: &Definition, mut fused: Definition) -> Definition {
    let back = root.back_face.as_deref().map_or("", |b| b.name.as_str());
    fused.name = format!("{} // {back}", root.name);
    fused.characteristics = root.card_characteristics().into_owned();
    fused.provenance = SourceProvenance {
        source_json: String::new(),
        abilities_json: String::new(),
        ..root.provenance.clone()
    };
    fused.capabilities = fused.requirements();
    fused
}
