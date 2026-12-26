//! Compositional lowering: one ability block at a time.
//!
//! The only lowering pipeline: every printed block is lowered independently
//! from its complete typed AST by small tables (`costs`, `events`,
//! `keywords`) plus the shared step lowerer, and the resulting definition is
//! admitted only by `mtg_contracts::composition`.
//!
//! Invariants: the exact archived source and AST hashes; the normalized
//! line/aggregate mirror; complete typed decoding with unknown fields
//! rejected; and an explicit rejection whenever a clause, operand or
//! reference is not consumed. Nothing here reads a card
//! name, an Oracle identity or a profile.
//!
//! CR 113.1-113.3, 602.1, 603.1, 608.2 (pinned 2026-11-06).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use vars::VarIds;

mod abilities;
mod activation_restrictions;
mod anchor_words;
mod block_account;
mod branched;
pub(crate) mod cast_options;
mod cast_restriction;
mod changed_text;
mod clauses;
pub(crate) mod condition;
mod conditional_mana;
pub(crate) mod control;
pub(crate) mod costs;
pub(crate) mod events;
mod face;
mod fuse;
mod gated;
pub(crate) mod inspection;
pub(crate) mod keywords;
pub(crate) mod links;
mod mana_steps;
pub(crate) mod meanings;
mod modal;
pub(crate) mod names;
mod opening_hand;
mod printed;
mod printed_alternative;
mod printed_keywords;
pub(crate) mod probe;
mod quoted;
pub(super) mod resolution_triggers;
mod room;
mod sagas;
pub(crate) mod takes;
pub(crate) mod turn_facts;
pub(crate) use turn_facts::{burial, candidate_damage, mana_spent, moves_this_turn, spent_amount};
pub(crate) mod vars;

pub(crate) use abilities::graveyard_source;
use abilities::{
    activation, activation_header, finish_printed_trigger, spend_trigger_rider, trigger,
    trigger_limit, trigger_zones,
};

use face::compose_face;
use quoted::{
    QuotedSite, ResolvingQuotes, granted_keyword, quoted_abilities, quoted_ability, quoted_path,
    replaced_draw,
};
pub(crate) use quoted::{
    TokenText, face_name, keyword_line, quote_text, resolving_quoted, token_labels,
};

/// Facts about the printed card that block tables may consult. A table never
/// sees sibling blocks, so a row cannot depend on the rest of the card.
pub(super) struct Card<'a> {
    pub name: &'a str,
    pub kind: CardKind,
    pub additional_types: &'a [CardKind],
    pub subtypes: &'a [String],
    /// CR 702.103a: a bestow card, whose permanent can be an Aura.
    pub bestows: bool,
    /// CR 709.5j: the door this face is, on a Room.
    pub door: Option<kir::SplitHalf>,
}
impl Card<'_> {
    /// CR 301.5, 303.4: an Equipment is attached as equipment and an Aura as
    /// an enchantment.
    pub fn attaches_as(&self, kind: ast::ObjectRefVariant29Ref) -> bool {
        match kind {
            ast::ObjectRefVariant29Ref::Enchanted => {
                self.bestows || self.subtypes.iter().any(|s| s == "Aura")
            }
            ast::ObjectRefVariant29Ref::Equipped => self.subtypes.iter().any(|s| s == "Equipment"),
        }
    }
    fn has_type(&self, kind: CardKind) -> bool {
        self.kind == kind || self.additional_types.contains(&kind)
    }
}

/// CR 301.5, 303.4: the subtype of a permanent attached as "equipped"
/// (an Equipment) or "enchanted" (an Aura).
pub(crate) fn attachment_subtype(kind: ast::ObjectRefVariant29Ref) -> &'static str {
    match kind {
        ast::ObjectRefVariant29Ref::Equipped => "Equipment",
        ast::ObjectRefVariant29Ref::Enchanted => "Aura",
    }
}

/// CR 301.5, 303.4: a static's "equipped" names an Equipment's host and
/// "enchanted" an Aura's. The lowered scope reads only the source's
/// attachment, so a printed word that names the other kind is rejected. In a
/// quote it names the host of whatever has the ability (CR 113.10a).
fn attachment_words(card: &Card<'_>, ability: &ast::Ability) -> Result<(), Failure> {
    let mut mismatched = false;
    let mut quote: Option<String> = None;
    ability.visit_operands(|path, node| {
        if (quote.as_ref()).is_some_and(|quote| path.starts_with(&**quote)) {
            return;
        }
        if let ast::AbilityNode::Ability(_) = node
            && !path.is_empty()
        {
            quote = Some(format!("{path}/"));
        }
        if let ast::AbilityNode::Object(ast::ObjectRef::Variant29(host)) = node {
            let printed = attachment_subtype(host.r#ref);
            mismatched |= !card.subtypes.iter().any(|s| s == printed)
                && !(card.bestows && host.r#ref == ast::ObjectRefVariant29Ref::Enchanted);
        }
    });
    if mismatched {
        return Err(unsupported("static", "static:attachment-kind"));
    }
    Ok(())
}

/// CR 207.2c: an ability word has no rules meaning, but it is printed. An
/// empty annotation, or one the block does not open with, is an archive
/// defect rather than something to ignore.
fn ability_word<'a>(word: &Option<String>, line: &'a str) -> Result<&'a str, Failure> {
    let Some(word) = word else {
        return Ok(line);
    };
    line.strip_prefix(&format!("{word} \u{2014} "))
        .filter(|_| !word.trim().is_empty())
        .ok_or_else(|| unsupported("abilities.abilityWord", "empty or unprinted annotation"))
}

/// CR 207.2c: the ability word a player sees for an ability that functions
/// from hand or graveyard, the only zones it names an ability in.
fn shown_name(word: &Option<String>, zone: FunctioningZone) -> Option<String> {
    matches!(zone, FunctioningZone::Hand | FunctioningZone::Graveyard)
        .then(|| word.clone())
        .flatten()
}

/// A typed ability can carry additional fields that the block tables do
/// not consume; keep their rejection at the ability header.
fn check_block_fields(fields: &[(&str, bool)]) -> Result<(), Failure> {
    match fields.iter().find(|(_, present)| *present) {
        Some((field, _)) => Err(unsupported(
            "compose.block",
            format!("unread ability field {field}"),
        )),
        None => Ok(()),
    }
}

fn direct_sentences(effects: &[ast::Sentence]) -> Result<(), Failure> {
    effects.iter().try_for_each(direct_sentence)
}

/// A direct sentence has no control positioning, fallback or unresolved scope.
fn direct_sentence(sentence: &ast::Sentence) -> Result<(), Failure> {
    let ast::Sentence {
        condition: _,
        condition_kind: _,
        condition_position,
        steps: _,
        otherwise,
        bindings: _,
        after_conditional: _,
    } = sentence;
    let field = if condition_position.is_some() {
        "conditionPosition"
    } else if otherwise.is_some() {
        "otherwise"
    } else {
        return Ok(());
    };
    Err(unsupported(
        "compose.step",
        format!(
            "unknown field `{field}`, expected one of `condition`, `conditionKind`, `bindings`, `steps`"
        ),
    ))
}

/// A sentence of `steps` alone.
pub(crate) fn core_sentence(
    steps: Vec<ast::Effect>,
    bindings: Option<Vec<ast::SentenceBindingsItem>>,
) -> ast::Sentence {
    ast::Sentence {
        condition: None,
        condition_kind: None,
        condition_position: None,
        steps,
        otherwise: None,
        bindings,
        after_conditional: None,
    }
}

/// Sentence conditions have no block table row; the shared step lowerer
/// would reject them later, but reject here with a stable reason. X
/// bindings ("where X is ...") lower in the shared step lowerer, as do the
/// sentences that read a choice enclosing them (CR 701.38a, 101.4), and a
/// test of the thing just chosen, which its choice lowers.
fn plain_sentences(effects: &[ast::Sentence]) -> Result<(), Failure> {
    let enclosed = |index: usize, s: &ast::Sentence| {
        s.condition.as_deref().is_some_and(control::reads_choice)
            && s.otherwise.is_none()
            && effects[..index]
                .iter()
                .any(|earlier| earlier.steps.last().is_some_and(control::encloses))
    };
    if effects.iter().enumerate().any(|(index, s)| {
        (s.condition.is_some() || s.condition_kind.is_some() || s.otherwise.is_some())
            && !enclosed(index, s)
            && !(index > 0 && control::tests_chosen(&effects[index - 1], s))
    }) {
        return Err(unsupported(
            "compose.effects",
            "conditional sentence outside the block tables",
        ));
    }
    Ok(())
}

/// Lower one block's sentences together, in printed order (CR 608.2c).
fn append_effects(
    program: &mut SpellProgram,
    sentences: &[ast::Sentence],
    block: usize,
    slots: &mut BTreeMap<String, u32>,
    context: Context,
    scope: impl Into<Scope>,
    vars: &VarIds,
) -> Result<(), Failure> {
    plain_sentences(sentences)?;
    append_spell_effects(program, sentences, block, slots, scope, context, vars)
}

/// CR 608.2c, 118.12: append a spell's peeled core sentences to `program`
/// with `lower`, then nest them under their control (`control::apply`),
/// never reaching the instructions before them. A non-modal spell's block
/// and each chosen mode of a modal spell lower here. Returns the first
/// instruction appended.
pub(crate) fn lower_controlled(
    program: &mut SpellProgram,
    slots: &mut BTreeMap<String, u32>,
    peeled: &control::Peeled<'_>,
    site: &control::Site<'_>,
    lower: impl Fn(
        &mut SpellProgram,
        &mut BTreeMap<String, u32>,
        &[ast::Sentence],
    ) -> Result<(), Failure>,
) -> Result<usize, Failure> {
    let (before, before_slots) = (program.clone(), slots.clone());
    let base = before.instructions.len();
    lower(program, slots, &peeled.sentences)?;
    let instructions = (&mut program.instructions, &program.targets[..]);
    control::apply(peeled, site, instructions, base, |prefix| {
        let (mut scratch, mut scratch_slots) = (before.clone(), before_slots.clone());
        lower(&mut scratch, &mut scratch_slots, prefix)?;
        Ok(scratch.instructions.split_off(base))
    })?;
    Ok(base)
}

/// The kernel scope a block's control nodes are attributed under. X is
/// admitted here; definition admission decides it (CR 107.3).
fn control_env<'a>(
    context: Context,
    source_zone: FunctioningZone,
    targets: &'a [TargetSpec],
    event: Option<&'a kir::EventPattern>,
) -> kir::Env<'a> {
    kir::Env {
        // Definition admission decides it, as for X.
        in_combat: true,
        cast_options: &[],
        given: None,
        links: crate::operands::kept_links(),
        // Definition admission decides it, as for X.
        aura: true,
        context,
        source_zone,
        targets,
        event,
        announced_x: true,
        // Definition admission decides it, as for X.
        divided: true,
        paid: match context {
            Context::Triggered => kir::PaidObjects::None,
            _ => kir::PaidObjects::Undecided,
        },
        exiles_source: false,
        chosen_counter_removal: false,
        granted: false,
    }
}

/// What keeps one record out of composition, for the gap report.
#[derive(Default)]
pub(super) struct Blockers {
    /// Every card-wide reference-graph failure, in the order `lower`
    /// enforces them before any block is inspected.
    pub bindings: Vec<Failure>,
    /// The first failure of every printed block that does not lower.
    pub blocks: Vec<(usize, Failure)>,
    /// A failure outside the blocks once binding checks are deferred: an
    /// integrity check before them or a card-wide step after them.
    pub card: Option<Failure>,
}

/// The sentinel a deferred composition returns once some block failed.
const BLOCKS_FAILED: &str = "blocks failed";

pub(super) fn lower(
    archive: &AcceptedArchive,
    record: &VerifiedRow,
) -> Result<Definition, Failure> {
    compose(archive, record, None)
}

/// A card-wide reference-graph check: enforced by `lower`, recorded (every
/// failure, in the enforced order) by `probe_blockers`.
fn binding_gate(
    check: Result<(), Failure>,
    deferred: &mut Option<&mut Blockers>,
) -> Result<(), Failure> {
    match (check, deferred) {
        (Err(failure), Some(found)) => {
            found.bindings.push(failure);
            Ok(())
        }
        (check, _) => check,
    }
}

fn compose(
    archive: &AcceptedArchive,
    record: &VerifiedRow,
    deferred: Option<&mut Blockers>,
) -> Result<Definition, Failure> {
    compose_card(archive, ingest::read_card(record)?, deferred)
}

/// The blocker probe's entry (`coverage/blocker_probe.rs`, its only caller):
/// the deferred blockers of a card it has already read (and possibly
/// edited), with the card-wide failure if one stopped it.
pub(crate) fn probe_blockers(archive: &AcceptedArchive, card: ingest::CardSource) -> Blockers {
    let mut found = Blockers::default();
    found.card = compose_card(archive, card, Some(&mut found))
        .err()
        .filter(|failure| !(failure.path == "compose" && failure.reason == BLOCKS_FAILED));
    found
}

fn compose_card(
    archive: &AcceptedArchive,
    mut card: ingest::CardSource,
    mut deferred: Option<&mut Blockers>,
) -> Result<Definition, Failure> {
    // The generated AST, the account and the lowering mirror all read an
    // explicit `null` as an absent term; the archive never prints one, so a
    // `null` anywhere (an object member or an array element) rejects under
    // its field's name before any decoder can drop it.
    for (source, face) in &card.faces {
        let printed: serde_json::Value = decode(face.abilities.get(), "abilities")?;
        if let Some(field) = null_field(&printed, "abilities") {
            return Err(unsupported("operand", format!("operand:ast:null:{field}")));
        }
        if !probe::skip_printed_lines() {
            printed_lines(source, face, card.verified_faces)?;
        }
    }
    let definition = match changed_text::texts(&card.faces)? {
        None => compose_text(archive, &mut card, deferred)?,
        Some(texts) => {
            card.faces = texts.printed;
            let printed = compose_text(archive, &mut card, deferred.as_deref_mut())?;
            card.faces = texts.changed;
            let changed = compose_text(archive, &mut card, deferred)?;
            changed_text::join(texts.keyword, texts.recorded, printed, changed)?
        }
    };
    definition
        .validate_for_archive(archive)
        .map_err(|e| unsupported("composition", e))?;
    Ok(definition)
}

/// The definition of the text in `card.faces`, taken from there.
fn compose_text(
    archive: &AcceptedArchive,
    card: &mut ingest::CardSource,
    mut deferred: Option<&mut Blockers>,
) -> Result<Definition, Failure> {
    // Rust accounts for every reference; a card it cannot account for is
    // rejected at the shape it declined.
    let (mut resolution, typed_faces, _kept) = block_account::account(card)?;
    if resolution.face_count() != card.faces.len() || typed_faces.len() != card.faces.len() {
        return Err(invalid("resolution", "missing or duplicated resolved face"));
    }
    if typed_faces
        .iter()
        .flat_map(|(typed, _)| typed)
        .any(|ability| {
            matches!(ability, ast::Ability::Triggered(triggered)
            if crate::resolution::printed_events::one(Some(&triggered.trigger))
                .is_some_and(|event| event.act == ast::HappenedAct::FinalChapter))
        })
    {
        return Err(unsupported(
            "compose.block",
            "trigger:final-chapter-ability",
        ));
    }
    // CR 702.102: the halves a fused lowering reads again.
    // CR 709.5: the halves a Room's both-unlocked lowering reads again.
    let fused_input =
        (fuse::printed(card) || card.is_room()).then(|| (card.faces.clone(), typed_faces.clone()));
    let mut evidence = keywords::Evidence::default();
    let mut lowered = Vec::new();
    let faces = std::mem::take(&mut card.faces).into_iter().zip(typed_faces);
    for (index, (face, typed_blocks)) in faces.enumerate() {
        resolution.select_face(index)?;
        let result = compose_face(
            archive,
            card,
            index,
            face,
            typed_blocks,
            &resolution,
            deferred.as_deref_mut(),
            None,
            &mut evidence,
        );
        match result {
            Ok(face) => lowered.push(face),
            Err(failure)
                if deferred.is_some()
                    && failure.path == "compose"
                    && failure.reason == BLOCKS_FAILED => {}
            Err(failure) => return Err(failure),
        }
    }
    if deferred
        .as_ref()
        .is_some_and(|found| !found.blocks.is_empty())
    {
        return Err(unsupported("compose", BLOCKS_FAILED));
    }
    let back = if lowered.len() == 2 {
        lowered.pop()
    } else {
        None
    };
    let mut front = lowered
        .pop()
        .ok_or_else(|| invalid("faces", "no lowered face"))?;
    evidence.check(&card.source)?;
    if card.layout.prototype() {
        if back.is_some() {
            return Err(invalid("faces", "prototype has a second printed part"));
        }
        front.layout = card.layout;
        front.back_face =
            Some(Box::new(front.prototype_part().ok_or_else(|| {
                unsupported("keyword", "missing prototype box")
            })?));
        front.capabilities = front.requirements();
    } else if let Some(mut back) = back {
        match card.layout {
            // CR 202.3b, 712.6d: the back face's mana value uses the front
            // face's mana cost.
            FaceLayout::Transforming => {
                back.characteristics.front_face_mana_value =
                    Some(front.characteristics.printed_mana_value());
            }
            // CR 202.2: the card's printed colors are its normal part's.
            FaceLayout::Inset(_) => {
                let printed: BTreeSet<_> = card.printed_colors().into_iter().flatten().collect();
                if front.characteristics.colors.iter().collect::<BTreeSet<_>>() != printed {
                    return Err(invalid(
                        "source.colors",
                        "normal part colors disagree with its mana cost",
                    ));
                }
            }
            FaceLayout::Split => {
                let colors: BTreeSet<_> = front
                    .characteristics
                    .colors
                    .iter()
                    .chain(&back.characteristics.colors)
                    .collect();
                if colors != card.printed_colors().into_iter().flatten().collect() {
                    return Err(unsupported(
                        "source.colors",
                        "split colors disagree with the combined mana cost",
                    ));
                }
            }
            FaceLayout::Single | FaceLayout::ModalDoubleFaced => {}
        }
        front.layout = card.layout;
        front.back_face = Some(Box::new(back));
        if let Some((faces, typed)) = fused_input {
            let room = card.is_room();
            let both = continued_face(archive, card, &mut resolution, &front, faces, typed, room)?;
            if room {
                front.room = Some(Box::new(room::states(&front, both)));
            } else {
                front.fused = Some(Box::new(fuse::finish(&front, both)));
            }
        }
        front.capabilities = front.requirements();
    }
    Ok(front)
}

/// CR 702.102b-d, 709.4c: the right half lowered again, continuing the
/// lowered left half: its program for a fused spell, its abilities for a
/// Room with both halves unlocked.
fn continued_face(
    archive: &AcceptedArchive,
    card: &CardSource,
    resolution: &mut resolution::Resolution,
    root: &Definition,
    faces: Vec<(SourceFace, ParseResult)>,
    typed: Vec<block_account::SplitBlocks>,
    room: bool,
) -> Result<Definition, Failure> {
    let back = root
        .back_face
        .as_deref()
        .ok_or_else(|| invalid("faces", "split card without its right half"))?;
    if room {
        room::admitted([root, back])?;
    } else {
        fuse::admitted(root, back)?;
    }
    let (Ok([left, right]), Ok([(left_typed, _), right_typed])) =
        (<[_; 2]>::try_from(faces), <[_; 2]>::try_from(typed))
    else {
        return Err(invalid("faces", "expected two split halves"));
    };
    let seed = fuse::Seed {
        left: root,
        lines: &left.1.lines,
        typed: &left_typed,
        room,
    };
    resolution.select_face(1)?;
    let right = compose_face(
        archive,
        card,
        1,
        right,
        right_typed,
        resolution,
        None,
        Some(&seed),
        &mut keywords::Evidence::default(),
    )?;
    Ok(right)
}

/// The normalized source must be the parsed blocks' text (blocks may group
/// its lines differently), and each line must carry the same AST as the
/// aggregate; nothing may be unaccounted.
/// Checked before the account reads either.
fn printed_lines(source: &SourceFace, result: &ParseResult, verified: bool) -> Result<(), Failure> {
    let normalized = source_lines(&source.oracle_text, &source.name, &source.type_line)?;
    let parsed: Vec<String> = result
        .lines
        .iter()
        .map(|l| normalization::literal_spelling(&l.text))
        .collect();
    // The same printed lines grouped into different blocks (the parser keeps
    // a rider line such as an ability-word "instead" with the block it
    // modifies) pass on; the account decides each block's extra lines.
    if normalized != parsed && normalized.join("\n") != parsed.join("\n") {
        return Err(
            if normalization::differs_only_in_self_names(
                &normalized,
                &parsed,
                &source.name,
                &source.type_line,
            ) {
                unsupported("lines", "self name spelled differently from the parse")
            } else {
                invalid(
                    "lines",
                    "source contains unaccounted or mismatched normalized blocks",
                )
            },
        );
    }
    if verified {
        // P6 already proved the aggregate and its blocks are the same AST.
        if result.lines.iter().any(|line| line.text.is_empty()) {
            return Err(invalid("lines", "line and aggregate ability disagree"));
        }
    } else {
        let original: Vec<serde_json::Value> = decode(result.abilities.get(), "abilities")?;
        for (line, ability) in result.lines.iter().zip(&original) {
            if &line.ability != ability || line.text.is_empty() {
                return Err(invalid("lines", "line and aggregate ability disagree"));
            }
        }
    }
    Ok(())
}
