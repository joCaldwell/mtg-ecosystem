//! CR 205.1a-b, 613.1d: the words for a continuous effect's changes, with one
//! phrase for what a card becomes.
use super::*;
use mtg_contracts::kir::nouns;
use mtg_contracts::kir::Supertype;

/// The card types an effect sets or adds, as a type line orders them.
const KIND_ORDER: [CardKind; 4] = [
    CardKind::Enchantment,
    CardKind::Artifact,
    CardKind::Land,
    CardKind::Creature,
];

/// What `changes` do, as one sentence; `quote` gives a change its printed
/// line by its place in the whole list. `None` when a change has no words.
pub(super) fn changes_text(
    viewer: PlayerId,
    changes: &[ResolvedChange],
    plural: bool,
    target_names: &[Option<String>],
    quote: impl Fn(usize, &ResolvedChange) -> Option<String>,
) -> Option<String> {
    let (taken, phrase) = becomes(changes, plural)?;
    let mut parts = vec![];
    for (at, change) in changes.iter().enumerate() {
        if taken.first() == Some(&at) {
            parts.push(phrase.clone());
        } else if !taken.contains(&at) {
            parts.push(
                quote(at, change)
                    .or_else(|| change_text(change, viewer, changes, plural, target_names))?,
            );
        }
    }
    (!parts.is_empty()).then(|| capital(&parts.join(", ")))
}

/// The phrase for what a card becomes and the places of the changes it says:
/// none without a type change. `None` when one of them has no words.
fn becomes(changes: &[ResolvedChange], plural: bool) -> Option<(Vec<usize>, String)> {
    let (mut kinds, mut subtypes) = (vec![], vec![]);
    let (mut sets_kinds, mut sets_subtypes, mut creature) = (false, false, false);
    for change in changes {
        let ResolvedChange::Types { types } = change else {
            continue;
        };
        match types {
            Change::SetCardTypes { kinds: stated } | Change::AddTypes { kinds: stated } => {
                if stated.is_empty() {
                    return None;
                }
                sets_kinds |= matches!(types, Change::SetCardTypes { .. });
                kinds.extend_from_slice(stated);
            }
            Change::Subtypes {
                op,
                family,
                subtypes: stated,
            } => {
                let stated = stated.listed()?;
                if !stated.is_empty() {
                    sets_subtypes |= *op == ChangeOp::Set;
                    creature |= *family == SubtypeFamily::Creature;
                    subtypes.extend_from_slice(stated);
                }
            }
            _ => {}
        }
    }
    if kinds.is_empty() && subtypes.is_empty() {
        return Some((vec![], String::new()));
    }
    kinds.sort_by_key(|kind| KIND_ORDER.iter().position(|k| k == kind));
    kinds.dedup();
    creature |= kinds.contains(&CardKind::Creature);
    let sets_types = sets_kinds || sets_subtypes;
    let sets_color = (changes.iter()).any(|change| {
        matches!(
            change,
            ResolvedChange::Colors {
                op: ChangeOp::Set,
                ..
            }
        )
    });
    // "Is also a blue Elemental" would say it keeps its old colors.
    let also = !sets_types && !sets_color;

    let (mut taken, mut legendary, mut size) = (vec![], false, None);
    let (mut colors, mut every_creature_type) = (vec![], false);
    for (at, change) in changes.iter().enumerate() {
        let takes = match change {
            ResolvedChange::SetPowerToughness {
                power: Some(power),
                toughness: Some(toughness),
            } if creature => {
                size = Some(format!("{power}/{toughness}"));
                true
            }
            ResolvedChange::Colors { op, colors: stated } if *op == ChangeOp::Set || also => {
                colors.extend(color_words(*op, stated)?);
                true
            }
            ResolvedChange::Types { types } => match types {
                Change::SetCardTypes { .. } | Change::AddTypes { .. } => true,
                Change::Subtypes { subtypes, .. } => !subtypes.listed()?.is_empty(),
                Change::AddSupertype {
                    supertype: Supertype::Legendary,
                } if !kinds.is_empty() => {
                    legendary = true;
                    true
                }
                Change::AllCreatureTypes if !kinds.is_empty() => {
                    every_creature_type = true;
                    true
                }
                _ => false,
            },
            _ => false,
        };
        if takes {
            taken.push(at);
        }
    }

    // CR 205.1a: without a stated card type the phrase names none, so
    // several cards are each what it says.
    let many = plural && !kinds.is_empty();
    let mut words: Vec<String> = vec![];
    words.extend(legendary.then(|| Supertype::Legendary.word().into()));
    words.extend(size);
    words.extend((!colors.is_empty()).then(|| list(&colors)));
    words.extend(subtypes);
    let last = kinds.len().saturating_sub(1);
    words.extend(kinds.iter().enumerate().map(|(at, &kind)| {
        let word = if many && at == last {
            nouns::plural(nouns::kind_word(kind))
        } else {
            nouns::kind_word(kind).to_owned()
        };
        word
    }));
    let noun = words.join(" ");
    let verb = match (many, plural) {
        (true, _) => "are",
        (false, true) => "each is",
        (false, false) => "is",
    };
    let also = if also { " also" } else { "" };
    let noun = if many { noun } else { article(&noun) };
    let with = if every_creature_type {
        " with all creature types"
    } else {
        ""
    };
    let ending = if sets_kinds && !kinds.contains(&CardKind::Creature) {
        if many {
            " and not creatures"
        } else {
            " and not a creature"
        }
    } else if !sets_types && sets_color {
        if many {
            " and keep their other types"
        } else {
            " and keeps its other types"
        }
    } else {
        ""
    };
    Some((taken, format!("{verb}{also} {noun}{with}{ending}")))
}
