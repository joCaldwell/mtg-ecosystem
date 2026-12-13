//! CR 205.1a–b, 205.3, 305.6–7, 613.1d: one layer-four change
//! per named card type operation and subtype family.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use ast::TypeChangeCardTypesOperation as Op;
use kir::{Change, ChangeOp, SubtypeFamily};

#[derive(Clone, Copy)]
pub(super) enum Site {
    Static,
    Resolving,
}

impl Site {
    fn gap(self, reason: &str) -> Failure {
        match self {
            Self::Static => unsupported("static", format!("static:modifier:{reason}")),
            Self::Resolving => verbs::step("modify-characteristics", reason),
        }
    }

    pub(super) fn lower(self, change: &ast::TypeChange) -> Result<Vec<Change>, Failure> {
        let resolving = matches!(self, Self::Resolving);
        if change.chosen_subtype.is_some() {
            return Err(self.gap("chosen_subtype"));
        }
        if resolving
            && change
                .card_types
                .as_ref()
                .is_some_and(|cards| cards.operation == Op::Set)
        {
            return Err(self.gap("card_type_set"));
        }
        if change.supertypes.is_some() {
            return Err(self.gap("supertype"));
        }
        let mut out = vec![];
        if let Some(cards) = &change.card_types {
            if resolving {
                // CR 205.1b: animation retains the other card types.
                if cards.operation != Op::Add {
                    return Err(self.gap("card_type_operation"));
                }
                let artifact = cards.types.iter().any(|k| k == "artifact");
                if cards.types.len() != 1 + usize::from(artifact)
                    || !cards.types.iter().any(|k| k == "creature")
                {
                    return Err(self.gap("animation_card_types"));
                }
                out.push(Change::AddTypes {
                    kinds: if artifact {
                        vec![CardKind::Artifact, CardKind::Creature]
                    } else {
                        vec![CardKind::Creature]
                    },
                });
            } else {
                let mut kinds = cards
                    .types
                    .iter()
                    .map(|k| card_kind(k, "static"))
                    .collect::<Result<Vec<_>, _>>()?;
                if cards.operation != Op::Add {
                    kinds.sort_unstable();
                }
                out.push(match cards.operation {
                    Op::Add if change.subtypes.is_none() => Change::AddTypes { kinds },
                    Op::Set => Change::SetCardTypes { kinds },
                    Op::Remove => Change::RemoveCardTypes { kinds },
                    _ => return Err(self.gap("type-operation")),
                });
            }
        }
        if let Some(items) = &change.subtypes {
            if items.is_empty() || (resolving && items.len() != 1) {
                return Err(self.gap("type_family"));
            }
            for item in items {
                let family = match item.family {
                    ast::SubtypeFamily::Creature => SubtypeFamily::Creature,
                    ast::SubtypeFamily::Land if !resolving => SubtypeFamily::Land,
                    ast::SubtypeFamily::Land => return Err(self.gap("land_subtypes")),
                    ast::SubtypeFamily::Enchantment
                        if matches!(&*item.types,
                        ast::TypeChangeSubtypesItemTypes::Array(names) if names.iter().any(|name| name == "Aura")) =>
                    {
                        return Err(self.gap("becomes_aura"));
                    }
                    _ => return Err(self.gap("type_family")),
                };
                let op = match item.operation {
                    Op::Add if resolving || (items.len() == 1 && change.card_types.is_none()) => {
                        ChangeOp::Add
                    }
                    Op::Set => ChangeOp::Set,
                    _ => return Err(self.gap("subtype_operation")),
                };
                let subtypes = match &*item.types {
                    ast::TypeChangeSubtypesItemTypes::Array(names)
                        if !resolving || !names.is_empty() =>
                    {
                        names.clone()
                    }
                    ast::TypeChangeSubtypesItemTypes::All(all)
                        if family == SubtypeFamily::Land
                            && op == ChangeOp::Add
                            && all.basic == Some(true) =>
                    {
                        kir::basic_land_types().iter().map(|&s| s.into()).collect()
                    }
                    _ => return Err(self.gap("subtype_list")),
                };
                out.push(Change::Subtypes {
                    op,
                    family,
                    subtypes,
                });
            }
        }
        if out.is_empty() {
            return Err(self.gap("type_operands"));
        }
        Ok(out)
    }
}
