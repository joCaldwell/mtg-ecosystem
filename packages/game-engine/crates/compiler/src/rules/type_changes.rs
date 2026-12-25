//! CR 205.1a–b, 205.3, 205.4, 305.6–7, 613.1d: one layer-four change
//! per named card type operation, subtype family and supertype.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use ast::TypeChangeCardTypesOperation as Op;
use kir::{Change, ChangeOp, SubtypeFamily, SubtypesValue, Supertype, ValueDomain};

/// The changes `change` prints, in the order one effect applies them: card
/// types, their subtypes, then supertypes. `choose` binds a type its player
/// names as the effect is applied (CR 608.2d); a static has none. `lasting`:
/// "the chosen type" is read once the resolution has ended.
pub(super) fn lower(
    change: &ast::TypeChange,
    gap: &dyn Fn(&str) -> Failure,
    lasting: bool,
    choose: &mut dyn FnMut(ValueDomain) -> Option<u32>,
) -> Result<Vec<Change>, Failure> {
    let ast::TypeChange {
        card_types,
        subtypes,
        chosen_subtype,
        supertypes,
    } = change;
    let mut out = vec![];
    if let Some(cards) = card_types {
        let mut kinds = (cards.types.iter())
            .map(|k| card_kind(k, "static"))
            .collect::<Result<Vec<_>, _>>()?;
        if cards.operation != Op::Add {
            kinds.sort_unstable();
        }
        out.push(match cards.operation {
            Op::Add => Change::AddTypes { kinds },
            Op::Set => Change::SetCardTypes { kinds },
            Op::Remove => Change::RemoveCardTypes { kinds },
        });
    }
    for item in subtypes.iter().flatten() {
        use ast::TypeChangeSubtypesItemTypes as Types;
        let family = match item.family {
            ast::SubtypeFamily::Creature => SubtypeFamily::Creature,
            ast::SubtypeFamily::Land => SubtypeFamily::Land,
            ast::SubtypeFamily::Artifact => SubtypeFamily::Artifact,
            ast::SubtypeFamily::Enchantment if matches!(&*item.types, Types::Array(names) if names.iter().any(|n| n == "Aura")) =>
            {
                return Err(gap("becomes_aura"));
            }
            _ => return Err(gap("type_family")),
        };
        let op = match item.operation {
            Op::Add => ChangeOp::Add,
            Op::Set => ChangeOp::Set,
            Op::Remove => match (&*item.types, family) {
                // CR 205.3i, 205.3m, 613.1d: replace the whole family.
                (Types::All(_), SubtypeFamily::Creature | SubtypeFamily::Land) => {
                    out.push(Change::Subtypes {
                        op: ChangeOp::Set,
                        family,
                        subtypes: SubtypesValue::list::<String>([]),
                    });
                    continue;
                }
                _ => return Err(gap("subtype_operation")),
            },
        };
        let subtypes = match &*item.types {
            Types::Array(names) if !names.is_empty() => SubtypesValue::list(names.iter().cloned()),
            Types::All(all) => match (family, op, all.basic) {
                (SubtypeFamily::Creature, ChangeOp::Add, None) => {
                    out.push(Change::AllCreatureTypes);
                    continue;
                }
                (SubtypeFamily::Land, ChangeOp::Add, Some(true)) => {
                    SubtypesValue::list(kir::basic_land_types().iter().copied())
                }
                _ => return Err(gap("subtype_list")),
            },
            Types::Choice(choice) if matches!(*choice.who, ast::PlayerRef::You(_)) => {
                use ast::TypeChangeSubtypesItemTypesChoiceCategory as Category;
                let domain = match choice.category {
                    Category::CreatureType => ValueDomain::any_creature_type(),
                    Category::BasicLandType => ValueDomain::basic_land_type(),
                };
                let var = choose(domain).ok_or_else(|| gap("subtype_choice"))?;
                SubtypesValue::Chosen {
                    of: kir::Ref::answer(var),
                }
            }
            _ => return Err(gap("subtype_list")),
        };
        out.push(Change::Subtypes {
            op,
            family,
            subtypes,
        });
    }
    if let Some(chosen) = chosen_subtype {
        out.push(of_chosen_type(chosen, lasting).ok_or_else(|| gap("chosen_subtype"))?);
    }
    if let Some(supertypes) = supertypes {
        use ast::TypeChangeSupertypesOperation as Operation;
        for name in &supertypes.types {
            let supertype = Supertype::named(name).ok_or_else(|| gap("supertype"))?;
            out.push(match supertypes.operation {
                Operation::Add => Change::AddSupertype { supertype },
                Operation::Remove => Change::RemoveSupertype { supertype },
            });
        }
    }
    if out.is_empty() {
        return Err(gap("type_operands"));
    }
    Ok(out)
}

/// CR 607.2d, 608.2c-d: "is the chosen type", with or without its other
/// types, whichever of creature and land type was chosen.
fn of_chosen_type(chosen: &ast::TypeChangeChosenSubtype, lasting: bool) -> Option<Change> {
    use ast::ObjectFilterChosenTypeKind::{Creature, Land};
    let (of, kind) = crate::operands::chosen_subtype(lasting)?;
    let family = match (kind, chosen.choice.kind) {
        (kir::ValueKind::CreatureType, None | Some(Creature)) => SubtypeFamily::Creature,
        (kir::ValueKind::LandType, None | Some(Land)) => SubtypeFamily::Land,
        _ => return None,
    };
    Some(Change::Subtypes {
        op: super::verbs::change_op(chosen.operation),
        family,
        subtypes: SubtypesValue::Chosen { of },
    })
}

/// CR 205.1a-b: what "becomes a [types]" changes. "In addition" keeps every
/// other type; "artifact creature" keeps the other card types but replaces
/// the creature types; anything else replaces the types it names.
pub(super) fn becomes(spec: &ast::BecomeSpec) -> ast::TypeChange {
    let adds = spec.in_addition == Some(ast::BecomeSpecInAddition::Types);
    let operation = if adds { Op::Add } else { Op::Set };
    let names = |types: &[String], kind: &str| types.iter().any(|t| t == kind);
    let mut subtypes: Vec<ast::TypeChangeSubtypesItem> = vec![];
    for subtype in spec.subtypes.iter().flatten() {
        let family = match kir::subtype_card_type(subtype) {
            Some(CardKind::Creature) => ast::SubtypeFamily::Creature,
            Some(CardKind::Land) => ast::SubtypeFamily::Land,
            Some(CardKind::Artifact) => ast::SubtypeFamily::Artifact,
            Some(CardKind::Enchantment) => ast::SubtypeFamily::Enchantment,
            _ => ast::SubtypeFamily::Spell,
        };
        if let Some(item) = subtypes.iter_mut().find(|item| item.family == family)
            && let ast::TypeChangeSubtypesItemTypes::Array(listed) = &mut *item.types
        {
            listed.push(subtype.clone());
            continue;
        }
        subtypes.push(ast::TypeChangeSubtypesItem {
            family,
            operation,
            types: Box::new(ast::TypeChangeSubtypesItemTypes::Array(vec![
                subtype.clone(),
            ])),
        });
    }
    ast::TypeChange {
        card_types: spec.types.as_ref().map(|types| {
            let keeps = adds || names(types, "artifact") && names(types, "creature");
            Box::new(ast::TypeChangeCardTypes {
                operation: if keeps { Op::Add } else { Op::Set },
                types: types.clone(),
            })
        }),
        subtypes: (!subtypes.is_empty()).then_some(subtypes),
        chosen_subtype: None,
        supertypes: None,
    }
}
