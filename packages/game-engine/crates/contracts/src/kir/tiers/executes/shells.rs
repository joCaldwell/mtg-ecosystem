use super::costs::{hybrid_symbol, spell_costs};
use super::programs::program;
use super::targets::enchant_target;
use super::{cell, name, surfaces};
use crate::*;

/// Complete admission of a composed definition. Nothing here defers to a
/// whole-card family, so a rejected row can never be reached another way.
pub(crate) fn validate<T>(
    d: &Definition,
    archive: Option<&AcceptedArchive>,
    inspect_source: impl FnOnce(&serde_json::Value) -> T,
) -> Result<T, String> {
    let p = &d.provenance;
    let source: serde_json::Value = strict_read(&p.source_json)?;
    let abilities_json = if d.layout.raw_parts() == 2 {
        let back = d.back_face.as_ref().ok_or("missing printed part")?;
        format!("[{},{}]", p.abilities_json, back.provenance.abilities_json)
    } else {
        format!("[{}]", p.abilities_json)
    };
    let accepted = match archive {
        Some(archive) => {
            p.archive_manifest_sha256 == archive.manifest_sha256
                && p.parser_sha256 == archive.parser_source_sha256
        }
        None => accepted_provenance(&p.archive_manifest_sha256, &p.parser_sha256),
    };
    if !accepted
        || sha256(p.source_json.as_bytes()) != p.source_sha256
        || sha256(abilities_json.as_bytes()) != p.ast_sha256
    {
        return Err("invalid source/AST provenance".into());
    }
    admit(d, Some(&source))?;
    Ok(inspect_source(&source))
}

/// The same admission for a bulk catalog definition, whose source text the
/// producer moved to the pinned `provenance.json` sidecar after checking it.
/// Every check but agreement with that printed source runs here; a sidecar
/// reader attaches the text and runs [`validate`].
pub(crate) fn validate_detached(d: &Definition) -> Result<(), String> {
    let p = &d.provenance;
    let detached = |p: &SourceProvenance| p.source_json.is_empty() && p.abilities_json.is_empty();
    if !detached(p)
        || d.back_face
            .as_ref()
            .is_some_and(|back| !detached(&back.provenance))
        || !accepted_provenance(&p.archive_manifest_sha256, &p.parser_sha256)
        || !bulk_catalog::is_sha256(&p.source_sha256)
        || !bulk_catalog::is_sha256(&p.ast_sha256)
    {
        return Err("invalid detached source provenance".into());
    }
    admit(d, None)
}

/// Every admission check after the source/AST pins, against the printed
/// `source` when it is attached.
fn admit(d: &Definition, source: Option<&serde_json::Value>) -> Result<(), String> {
    admit_shape(d, source)?;
    // The checker is the one authority on a definition's KIR: what
    // [`kir::definition_tiers`] refuses is never admitted, so compile
    // admission, catalog loading and the tier scan agree.
    kir::definition_tiers(d).map(|_| ()).map_err(String::from)
}

/// CR 113.6n: a printed exception is one complete, indexed construction
/// rule. The pinned AST supplies the amount, including spelled-out numbers.
fn check_deck_limit(d: &Definition, source: Option<&serde_json::Value>) -> Result<(), String> {
    let error = "invalid deck construction rule";
    let Some(limit) = d.deck_limit else {
        return if d.provenance.abilities_json.contains("\"deck-copy-limit\"") {
            Err(error.into())
        } else {
            Ok(())
        };
    };
    if !d.layout.is_single() {
        return Err(error.into());
    }
    let labels = d.source_labels.as_ref().ok_or(error)?;
    let block = limit.block as usize;
    let label = labels.blocks.get(block).ok_or(error)?;
    let name = serde_json::to_string(&d.name).map_err(|_| error)?;
    let line = label.replace(&name, &d.name);
    let wording = line
        .strip_suffix('.')
        .unwrap_or(&line)
        .strip_prefix("A deck can have ")
        .and_then(|rest| rest.strip_suffix(&format!(" cards named {}", d.name)))
        .ok_or(error)?;
    let matches = match limit.maximum {
        None => wording == "any number of",
        Some(n) => wording.strip_prefix("up to ").is_some_and(|count| {
            let n = n.get();
            count == n.to_string()
                || n == 1 && count == "one"
                || n.checked_sub(2)
                    .and_then(|i| kir::nouns::COUNT_WORDS.get(i as usize))
                    == Some(&count)
        }),
    };
    if !matches || !labels.text.lines().any(|text| text == line) {
        return Err(error.into());
    }
    if let Some(source) = source {
        let ast: serde_json::Value = strict_read(&d.provenance.abilities_json)?;
        let mut effect = serde_json::json!({"static":"deck-copy-limit","name":{"name":"literal","value":d.name},"during":"deck-construction"});
        if let Some(n) = limit.maximum {
            effect["maximum"] = n.get().into();
        }
        if source["name"] != d.name
            || ast[block] != serde_json::json!({"kind":"static","effect":effect})
        {
            return Err(error.into());
        }
    }
    Ok(())
}

fn admit_shape(d: &Definition, source: Option<&serde_json::Value>) -> Result<(), String> {
    check_deck_limit(d, source)?;
    if d.layout.prototype() != d.prototype.is_some()
        || d.back_face
            .iter()
            .chain(&d.fused)
            .any(|part| part.prototype.is_some())
        || source.is_some_and(|s| d.layout.raw_parts() == 1 && !s["card_faces"].is_null())
    {
        return Err("unexpected alternate characteristics".into());
    }
    // Scryfall's layout names the printed relationship of the two parts
    // (https://scryfall.com/docs/api/layouts); every other layout rejects.
    let layout = match source {
        Some(source) => FaceLayout::printed(source).ok_or("unsupported printed layout")?,
        None => d.layout,
    };
    if d.layout != layout || d.back_face.is_some() == layout.is_single() {
        return Err("definition layout disagrees with its printed source".into());
    }
    if (d.fused.is_some() || d.room.is_some()) && layout != FaceLayout::Split {
        return Err("only a split card has a fused or Room definition".into());
    }
    // CR 709.5c: only a Room's halves trigger on an unlocked door.
    if d.room.is_none()
        && std::iter::once(d)
            .chain(d.back_face.as_deref())
            .any(|face| !unlocked_doors(face).is_empty())
    {
        return Err("only a Room triggers on an unlocked door".into());
    }
    if d.back_face
        .iter()
        .chain(&d.fused)
        .any(|part| part.deck_limit.is_some())
    {
        return Err("construction rule on a secondary part".into());
    }
    let Some(back) = &d.back_face else {
        if d.only_from_graveyard
            || d.characteristics.front_face_mana_value.is_some()
            || spell_inset(d)
        {
            return Err("single-face definition has two-part characteristics".into());
        }
        return validate_face(d, source);
    };
    if layout.prototype() {
        return validate_prototype(d, back, source);
    }
    let printed = source
        .map(|source| {
            source["card_faces"]
                .as_array()
                .filter(|faces| faces.len() == 2)
                .ok_or("two-part definition requires two printed faces")
        })
        .transpose()?;
    let printed_identity = source
        .map(|source| {
            serde_json::to_value(&d.characteristics.color_identity)
                .map(|identity| source["color_identity"] != identity)
        })
        .transpose()
        .map_err(|e| e.to_string())?;
    // CR 702.127a: at most one half of a split spell has aftermath.
    if (d.only_from_graveyard && back.only_from_graveyard)
        || (layout != FaceLayout::Split && (d.only_from_graveyard || back.only_from_graveyard))
    {
        return Err("aftermath requires a single marked split half".into());
    }
    if !back.layout.is_single()
        || back.back_face.is_some()
        || back.fused.is_some()
        || back.room.is_some()
        || back.oracle_id != d.oracle_id
        || back.characteristics.color_identity != d.characteristics.color_identity
        || printed_identity == Some(true)
        || [d, back].into_iter().enumerate().any(|(i, face)| {
            printed.is_some_and(|printed| printed[i]["name"] != face.name)
                || face.source_labels.is_none()
                || face.opening(CastZone::Graveyard).is_some()
        })
        || d.characteristics.front_face_mana_value.is_some()
        || spell_inset(d)
    {
        return Err("unsupported or inconsistent two-part definition".into());
    }
    let permanent = |d: &Definition| {
        !matches!(
            d.characteristics.kind,
            CardKind::Instant | CardKind::Sorcery
        )
    };
    let shape = match d.layout {
        FaceLayout::ModalDoubleFaced => {
            back.characteristics.front_face_mana_value.is_none() && !spell_inset(back)
        }
        // CR 712.2, 712.6d, 202.3b: the back face of an admitted transforming
        // card is a permanent; it has no mana cost and takes its mana value
        // from the front face's mana cost. The front may be a sorcery, whose
        // card enters with its back face up (CR 712.11).
        FaceLayout::Transforming => {
            let c = &back.characteristics;
            (permanent(d) || d.characteristics.kind == CardKind::Sorcery)
                && permanent(back)
                && c.no_mana_cost
                && c.mana_cost.is_zero()
                && c.hybrid_mana.is_empty()
                && !back.announces_x()
                && !d.announces_x()
                && c.front_face_mana_value.as_ref()
                    == Some(
                        &Characteristics {
                            mana_cost_x: 0,
                            front_face_mana_value: None,
                            ..d.characteristics.clone()
                        }
                        .printed_mana_value(),
                    )
                && !spell_inset(back)
        }
        // CR 716.2–3, 723.2–3: the inset spell is an instant or sorcery spell
        // with no ability other than its spell effect; the card's normal
        // characteristics are a permanent's.
        FaceLayout::Inset(_) => {
            permanent(d)
                && !permanent(back)
                && layout.spell_subtype().map_or_else(
                    || !spell_inset(back),
                    |subtype| back.characteristics.subtypes == [subtype],
                )
                && back.spell.is_some()
                && back.characteristics.front_face_mana_value.is_none()
                && back.activated.is_empty()
                && back.triggered.is_empty()
                && back.mana_abilities.is_empty()
                && back.static_abilities.is_empty()
                && named_only(&back.keywords)
                && back.protection_qualities.is_empty()
        }
        // CR 709.3–4: both parts must be complete spell programs; permanent
        // splits need distinct rules. CR 702.102a: a card printing Fuse has
        // the fused definition, and only such a card.
        FaceLayout::Split if d.room.is_some() => {
            [d, back].iter().all(|half| {
                permanent(half)
                    && half.characteristics.kind == CardKind::Enchantment
                    && half.characteristics.additional_types.is_empty()
                    && half.characteristics.subtypes == ["Room"]
                    && half.characteristics.front_face_mana_value.is_none()
                    && half
                        .spell
                        .as_ref()
                        .is_some_and(|spell| spell.resolution == crate::SpellResolution::Permanent)
            }) && d.fused.is_none()
        }
        FaceLayout::Split => {
            let fuse = source
                .and_then(|source| source["keywords"].as_array())
                .map(|ks| ks.iter().any(|k| k == "Fuse"));
            fuse.is_none_or(|fuse| fuse == d.fused.is_some())
                && [d, back].iter().all(|half| {
                    !permanent(half)
                        && !spell_inset(half)
                        && half.characteristics.front_face_mana_value.is_none()
                        && half.spell.is_some()
                        && half.activated.is_empty()
                        && half.triggered.is_empty()
                        && half.static_abilities.is_empty()
                        && half.mana_abilities.is_empty()
                        && named_only(&half.keywords)
                        && half.protection_qualities.is_empty()
                })
        }
        FaceLayout::Single => false,
    };
    if !shape {
        return Err("unsupported or inconsistent two-part definition".into());
    }
    let mut back_provenance = back.provenance.clone();
    back_provenance
        .abilities_json
        .clone_from(&d.provenance.abilities_json);
    if back_provenance != d.provenance {
        return Err("two-part source provenance differs by face".into());
    }
    validate_face(d, printed.map(|printed| &printed[0]))?;
    validate_face(back, printed.map(|printed| &printed[1]))?;
    if let Some(room) = &d.room {
        return validate_room(d, back, room);
    }
    d.fused
        .as_deref()
        .map_or(Ok(()), |fused| validate_fused(d, back, fused))
}

/// CR 719.2–5: a derived leaf cannot supply any independent text or ability.
fn validate_prototype(
    d: &Definition,
    back: &Definition,
    source: Option<&serde_json::Value>,
) -> Result<(), String> {
    let printed = d.prototype.as_ref().ok_or("missing prototype box")?;
    let line = printed.line();
    let block = printed.block as usize;
    if d.characteristics.kind != CardKind::Creature
        || d.only_from_graveyard
        || d.characteristics.front_face_mana_value.is_some()
        || !printed.cost.is_valid()
        || printed.cost.is_zero()
        || !d.source_labels.as_ref().is_some_and(|labels| {
            labels.blocks.get(block) == Some(&line)
                && labels
                    .text
                    .lines()
                    .filter(|text| text.starts_with("Prototype "))
                    .count()
                    == 1
                && labels
                    .text
                    .lines()
                    .any(|text| text == line || text.starts_with(&format!("{line} (")))
        })
        || d.prototype_part().as_ref() != Some(back)
    {
        return Err("prototype differs from printed characteristics".into());
    }
    if let Some(source) = source {
        let ast: serde_json::Value = strict_read(&d.provenance.abilities_json)?;
        let text = printed.cost.symbols();
        let symbols: Vec<_> = text
            .trim_start_matches('{')
            .trim_end_matches('}')
            .split("}{")
            .collect();
        let expected = serde_json::json!({"kind":"keywords","keywords":[{
            "keyword":"prototype","cost":[{"cost":"mana","symbols":symbols}],
            "prototype":{"power":{"amount":"fixed","value":printed.power},
                         "toughness":{"amount":"fixed","value":printed.toughness}}
        }]});
        if ast[block] != expected
            || source["name"] != d.name
            || source["color_identity"]
                != serde_json::to_value(&d.characteristics.color_identity)
                    .map_err(|e| e.to_string())?
        {
            return Err("prototype does not match source".into());
        }
    }
    validate_face(d, source)?;
    validate_face(back, source)
}

/// CR 709.5c, 709.5h: the doors whose unlocking `d`'s triggers watch.
fn unlocked_doors(d: &Definition) -> BTreeSet<kir::SplitHalf> {
    d.triggered
        .iter()
        .filter_map(|ability| ability.condition.event())
        .flat_map(kir::EventPattern::alternatives)
        .filter_map(|pattern| match pattern {
            kir::EventPattern::MarkGained {
                is: Some(kir::MarkIs::Half(half)),
                ..
            } => Some(*half),
            _ => None,
        })
        .collect()
}

/// CR 709.4, 709.5: a Room's locked values keep only the shared type line;
/// its both-unlocked values have the combined characteristics, both names
/// and the left half's abilities before the right half's. Each half watches
/// only its own door.
fn validate_room(d: &Definition, back: &Definition, room: &RoomStates) -> Result<(), String> {
    use kir::SplitHalf::{Left, Right};
    let (locked, both) = (&room.locked, &room.unlocked);
    let mut provenance = d.provenance.clone();
    provenance.source_json.clear();
    provenance.abilities_json.clear();
    let shell = |state: &Definition| {
        state.layout.is_single()
            && state.back_face.is_none()
            && state.fused.is_none()
            && state.room.is_none()
            && state.oracle_id == d.oracle_id
            && state.provenance == provenance
    };
    fn concat<T: Clone>(left: &[T], right: &[T]) -> Vec<T> {
        [left, right].concat()
    }
    let doors = |face: &Definition, half| unlocked_doors(face).iter().all(|door| *door == half);
    if !shell(locked)
        || !shell(both)
        || !locked.name.is_empty()
        || locked.characteristics
            != (Characteristics {
                hybrid_mana: vec![],
                no_mana_cost: true,
                mana_cost: ManaCost::default(),
                mana_cost_x: 0,
                colors: vec![],
                front_face_mana_value: None,
                ..d.characteristics.clone()
            })
        || !locked.activated.is_empty()
        || !locked.triggered.is_empty()
        || !locked.static_abilities.is_empty()
        || !locked.mana_abilities.is_empty()
        || !locked.keywords.is_empty()
        || !locked.protection_qualities.is_empty()
        || locked.capabilities != locked.requirements()
        || both.name != format!("{} // {}", d.name, back.name)
        || both.characteristics != *d.card_characteristics()
        || both.activated.len() != d.activated.len() + back.activated.len()
        || both.triggered != concat(&d.triggered, &back.triggered)
        || both.static_abilities.len() != d.static_abilities.len() + back.static_abilities.len()
        || both.mana_abilities != concat(&d.mana_abilities, &back.mana_abilities)
        || both.keywords != concat(&d.keywords, &back.keywords)
        || !doors(d, Left)
        || !doors(back, Right)
    {
        return Err("inconsistent Room definition".into());
    }
    surfaces(locked)?;
    validate_face(both, None)
}

/// CR 702.102b-d, 709.4d: the fused split spell has the halves' combined
/// characteristics and both names, and its one program announces the left
/// half's targets and then the right half's. It has no source text of its own.
fn validate_fused(d: &Definition, back: &Definition, fused: &Definition) -> Result<(), String> {
    let program = |d: &Definition| {
        d.spell
            .as_ref()
            .map(|p| (p.targets.len(), p.instructions.len()))
    };
    let mut provenance = d.provenance.clone();
    provenance.source_json.clear();
    provenance.abilities_json.clear();
    let halves = program(d).zip(program(back));
    if !fused.layout.is_single()
        || fused.back_face.is_some()
        || fused.fused.is_some()
        || fused.oracle_id != d.oracle_id
        || fused.name != format!("{} // {}", d.name, back.name)
        || fused.characteristics != *d.card_characteristics()
        || fused.provenance != provenance
        || fused.modal_spell.is_some()
        || fused.cost_announces_x()
        || program(fused) != halves.map(|((t, i), (bt, bi))| (t + bt, i + bi))
        || !fused.cast_options.iter().all(CastOption::required)
        || !fused.activated.is_empty()
        || !fused.triggered.is_empty()
        || !fused.static_abilities.is_empty()
        || !fused.mana_abilities.is_empty()
        || fused
            .keywords
            .iter()
            .any(|k| k.name != KeywordAbility::Fuse)
        || !fused.protection_qualities.is_empty()
        || fused.only_from_graveyard
        || fused.cast_restriction.is_some()
    {
        return Err("inconsistent fused split definition".into());
    }
    validate_face(fused, None)
}

/// CR 716.2, 721.2: the subtype is reserved for the matching spell inset.
fn spell_inset(d: &Definition) -> bool {
    d.characteristics
        .subtypes
        .iter()
        .any(|s| matches!(s.as_str(), "Adventure" | "Omen"))
}

fn validate_face(d: &Definition, source: Option<&serde_json::Value>) -> Result<(), String> {
    let c = &d.characteristics;
    if d.oracle_id.is_empty()
        || d.name.is_empty()
        || source
            .is_some_and(|s| c.no_mana_cost != s["mana_cost"].as_str().is_none_or(str::is_empty))
        || !c.mana_cost.is_valid()
        || c.colors.contains(&Color::C)
        || c.color_identity.contains(&Color::C)
        || d.capabilities != d.requirements()
    {
        return Err("invalid identity, characteristics, or capability closure".into());
    }
    if let Some(labels) = &d.source_labels
        && (source
            .is_some_and(|source| source["oracle_text"].as_str() != Some(labels.text.as_str()))
            || !labels_fit(d, labels))
    {
        return Err("invalid source label provenance".into());
    }
    surfaces(d)
}

/// Whether `labels` names one printed block for each ability of `d` and one
/// for each block its programs read: a printed face's, or a token's.
pub(crate) fn labels_fit(d: &Definition, labels: &crate::SourceLabels) -> bool {
    let blocks = labels.blocks.len();
    labels.blocks.iter().all(|s| !s.is_empty())
        && labels
            .activated
            .iter()
            .chain(&labels.triggered)
            .chain(&labels.mana)
            .chain(&labels.statics)
            .all(|b| (*b as usize) < blocks)
        && labels.activated.len() == d.activated.len()
        && labels.triggered.len() == d.triggered.len()
        && labels.mana.len() == d.mana_abilities.len()
        && labels.statics.len() == d.static_abilities.len()
        && d.spell_programs()
            .chain(d.activated.iter().flat_map(ActivatedAbility::programs))
            .chain(d.triggered.iter().flat_map(TriggeredAbility::programs))
            .flat_map(|program| &program.instructions)
            .all(|instruction| (instruction.source_block() as usize) < blocks)
        && labels.clauses.is_sorted_by(|a, b| a.at < b.at)
        && labels
            .clauses
            .iter()
            .all(|clause| !clause.text.is_empty() && clause_in_range(d, labels, clause.at))
}

/// Whether a clause key names a block, or a grant change, of `d`.
fn clause_in_range(d: &Definition, labels: &crate::SourceLabels, at: crate::ClauseAt) -> bool {
    let grant = |changes: &[kir::Change], change: u32| {
        matches!(
            changes.get(change as usize),
            Some(kir::Change::GrantAbility { .. })
        )
    };
    match at {
        crate::ClauseAt::Followup { block } => (block as usize) < labels.blocks.len(),
        crate::ClauseAt::Static {
            static_ability,
            change,
        } => match d
            .static_abilities
            .get(static_ability as usize)
            .map(|s| &s.effect)
        {
            Some(StaticEffect::Continuous(kir::Lasting { changes, .. })) => grant(changes, change),
            Some(StaticEffect::EnterAsCopy { exceptions, .. }) => matches!(
                exceptions.get(change as usize),
                Some(kir::CopyException::Ability { .. })
            ),
            _ => false,
        },
        crate::ClauseAt::Step { step, change } => match d.grant_steps().get(step as usize) {
            Some((_, Verb::Continuous(kir::Lasting { changes, .. }))) => grant(changes, change),
            // CR 114.2: an emblem's one quote.
            Some((_, Verb::CreateEmblem { .. })) => change == 0,
            _ => false,
        },
    }
}

/// CR 715.1a–3: chapters are independent of other permanent abilities. A
/// double-faced card may have a Saga on either face.
pub(super) fn check_saga_shell(d: &Definition) -> Result<(), String> {
    let c = &d.characteristics;
    if c.has_subtype("Saga")
        && (!c.is_saga()
            || !matches!(
                d.layout,
                FaceLayout::Single | FaceLayout::Transforming | FaceLayout::ModalDoubleFaced
            )
            || !d.triggered.iter().any(|a| a.chapter.is_some()))
    {
        return cell("shell", "saga");
    }
    Ok(())
}

/// CR 103.6b, 603.7: a reveal creates exactly its one delayed step
/// trigger, before the first turn, from its owner's hand.
pub(super) fn check_opening_hand(d: &Definition) -> Result<(), String> {
    if let Some(crate::OpeningHandAction::Reveal { program: p }) = &d.opening_hand_action {
        let delayed_step = matches!(
            p.instructions.as_slice(),
            [Instruction::Kernel {
                node: kir::Node::Delayed {
                    ability,
                    waits,
                    take,
                },
                ..
            }] if take.is_empty()
                && *waits == kir::Waits::next()
                && matches!(
                    ability.condition.event(),
                    Some(kir::EventPattern::StepBegins { .. })
                )
        );
        if !delayed_step || !p.targets.is_empty() {
            return cell("opening_hand", "reveal_program");
        }
        program(p, Context::Triggered, FunctioningZone::Hand, None, false)?;
    }
    Ok(())
}

pub(super) fn check_characteristics(d: &Definition) -> Result<(), String> {
    let c = &d.characteristics;
    // A spell's X and hybrid or
    // Phyrexian symbols are announced while casting (CR 107.3, 107.4e-f,
    // 601.2b/f); a land has no mana cost to announce (CR 305.1).
    // CR 205.4: the basic supertype is admitted only on a land, whose shell
    // below then requires the land's intrinsic mana (CR 305.6).
    // CR 107.4e-f: a two-color hybrid symbol names two distinct colors and a
    // Phyrexian symbol one color and its 2-life alternative.
    if (c.no_mana_cost
        && (!c.mana_cost.is_zero() || !c.hybrid_mana.is_empty() || c.mana_cost_x != 0))
        || ((!c.hybrid_mana.is_empty() || d.announces_x()) && d.spell.is_none())
        || !c.hybrid_mana.iter().all(hybrid_symbol)
        || (c.kind == CardKind::Planeswalker) != c.loyalty.is_some()
        || c.loyalty.as_ref().is_some_and(Quantity::is_negative)
        || (c.basic && c.kind != CardKind::Land)
        || c.subtypes.iter().any(|s| {
            // CR 716.2: only an instant or sorcery Adventure; `validate`
            // admits it only as an adventurer's back part.
            (unsupported_rules_subtype(s)
                && s != "Saga"
                && !(s == "Spacecraft" && c.kind == CardKind::Artifact)
                && !(matches!(s.as_str(), "Class" | "Case")
                    && c.kind == CardKind::Enchantment
                    && c.subtypes.len() == 1
                    && d.layout == FaceLayout::Single
                    && d.back_face.is_none())
                && !(matches!(s.as_str(), "Adventure" | "Omen")
                    && matches!(c.kind, CardKind::Instant | CardKind::Sorcery)
                    && c.subtypes.len() == 1)
                // CR 709.5: a Room half or lock state; the split shell checks
                // the Room itself.
                && !(s == "Room"
                    && c.kind == CardKind::Enchantment
                    && c.subtypes == ["Room"]
                    && c.additional_types.is_empty()))
                || (s == "Vehicle" && (c.kind != CardKind::Artifact || c.subtypes != ["Vehicle"]))
                || (s == "Aura" && !c.has_type(CardKind::Enchantment))
                // CR 301.5c: a creature is attached only with reconfigure.
                || (s == "Equipment"
                    && (!c.has_type(CardKind::Artifact)
                        || c.has_type(CardKind::Creature)
                            && !(d.keywords.iter())
                                .any(|k| k.name == KeywordAbility::Reconfigure)))
                || (c.kind != CardKind::Land && basic_land_color(s).is_some())
        })
        || c.subtypes.iter().collect::<BTreeSet<_>>().len() != c.subtypes.len()
        || (c.all_creature_types && !c.can_have_creature_types())
        || match c.additional_types.as_slice() {
            [] => false,
            [CardKind::Kindred] => !c.kind.accepts_kindred(),
            // CR 205.2b, 305.9: an artifact land keeps Land as primary.
            extra => {
                !matches!(
                    c.kind,
                    CardKind::Creature | CardKind::Artifact | CardKind::Land
                ) || extra.iter().any(|k| {
                    !matches!(k, CardKind::Artifact | CardKind::Enchantment) || *k == c.kind
                }) || extra.windows(2).any(|w| w[0] >= w[1])
            }
        }
    {
        return cell("shell", "characteristics");
    }
    Ok(())
}

fn creature_toughness_ok(d: &Definition, n: &Quantity) -> bool {
    if *n > Quantity::zero() {
        return true;
    }
    // CR 604.3, 613.4a: a characteristic-defining ability
    // supplies the toughness; zero is a state-based death.
    // CR 707.5: so does an entry copy's original, and a
    // declined copy is a 0/0 that dies (CR 704.5f).
    if d.static_abilities.iter().any(|a| {
        matches!(
            a.effect,
            kir::StaticEffect::DefinePowerToughness {
                toughness: Some(_),
                ..
            } | kir::StaticEffect::EnterAsCopy { .. }
        )
    }) {
        return true;
    }
    // CR 611.3c, 613.4c, 704.5f: a continuous self-bonus
    // applies before state-based actions. A zero bonus
    // can still leave the creature with lethal toughness.
    if d.static_abilities.iter().any(|a| {
        matches!(
            &a.effect,
            kir::StaticEffect::Continuous(kir::Lasting { hold: kir::Open { scope: kir::Scope::Source, condition: None }, changes })
                if changes.iter().any(|change| matches!(change,
                    kir::Change::PowerToughness { toughness, .. }
                    if toughness.as_fixed().is_none_or(|v| *v > Quantity::zero())))
        )
    }) {
        return true;
    }
    // CR 122.6 and 704.5f: entry counters contribute before
    // the first state-based toughness check.
    let mut entry_toughness = n.clone();
    for ability in &d.static_abilities {
        if let kir::StaticEffect::EntersWithCounters {
            kind: kir::CounterKind::PlusOnePlusOne,
            affects: kir::Scope::Source,
            amount,
            condition: None,
            instead: false,
            ..
        } = &ability.effect
            && (*amount != kir::Amount::announced_x() || d.announces_x())
        {
            let Some(count) = amount.as_fixed() else {
                return true;
            };
            entry_toughness.add(count);
        }
    }
    entry_toughness > Quantity::zero()
}

pub(super) fn check_card_kind_shell(d: &Definition) -> Result<(), String> {
    let c = &d.characteristics;
    let cast_timing = if c.kind == CardKind::Instant || d.keywords.has(KeywordAbility::Flash) {
        SpellTiming::Instant
    } else {
        SpellTiming::MainPhase
    };
    let permanent_spell = |p: &SpellProgram| {
        p.functioning_zone == FunctioningZone::Stack
            && p.timing == cast_timing
            && p.resolution == SpellResolution::Permanent
            && (if c.is_aura() {
                enchant_target(&p.targets)
            } else {
                p.targets.is_empty()
            })
            && p.instructions.is_empty()
            && spell_costs(d)
            && d.cast_options
                .iter()
                .all(|option| option.then != Some(CastDeparture::OwnerHand))
    };
    let shell = match c.kind {
        CardKind::Kindred => false,
        // CR 302, 208: a creature card has printed power and toughness.
        CardKind::Creature => {
            c.power.is_some()
                && c.toughness
                    .as_ref()
                    .is_some_and(|n| creature_toughness_ok(d, n))
                && d.intrinsic_zone.is_none()
                && d.spell.as_ref().is_some_and(permanent_spell)
        }
        CardKind::Artifact | CardKind::Enchantment | CardKind::Planeswalker => {
            (if c.subtypes == ["Vehicle"] && c.kind == CardKind::Artifact {
                c.power.is_some() && c.toughness.is_some()
            } else {
                c.power.is_none() && c.toughness.is_none()
            }) && d.intrinsic_zone.is_none()
                && d.spell.as_ref().is_some_and(permanent_spell)
        }
        // CR 305.1, 305.9: lands are played, never cast, and have no mana cost.
        // CR 305.6: a land with a basic land type has its intrinsic mana
        // ability beside any printed one. Its subtypes are either all basic
        // land types or all descriptive.
        CardKind::Land => {
            let typed = c
                .subtypes
                .iter()
                .filter(|s| basic_land_color(s).is_some())
                .count();
            (typed == 0 || typed == c.subtypes.len())
                // CR 305.9: a land may also be exactly an artifact; it is
                // still only played, never cast.
                && matches!(c.additional_types.as_slice(), [] | [CardKind::Artifact])
                && c.no_mana_cost
                && c.mana_cost.is_zero()
                && c.power.is_none()
                && c.toughness.is_none()
                && d.spell.is_none()
                && d.cast_options.is_empty()
                && d.intrinsic_zone == Some(FunctioningZone::Battlefield)
        }
        CardKind::Instant | CardKind::Sorcery => {
            c.power.is_none()
                && c.toughness.is_none()
                && d.intrinsic_zone.is_none()
                && d.activated.iter().all(|a| {
                    matches!(
                        a.functioning_zone,
                        FunctioningZone::Hand | FunctioningZone::Graveyard
                    )
                })
                && d.mana_abilities.is_empty()
                && d.spell.as_ref().is_some_and(|p| p.timing == cast_timing)
        }
    };
    if !shell {
        return cell("shell", name(&c.kind));
    }
    Ok(())
}

/// Keywords that bring what a spell needs, none that works on a permanent.
fn named_only(keywords: &[Keyword]) -> bool {
    keywords.iter().all(|k| !k.name.facts().whole)
}
