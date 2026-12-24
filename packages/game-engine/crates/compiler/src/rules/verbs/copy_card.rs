//! CR 707.12: the controller copies exiled cards in exile; a later step of
//! the instruction may cast the copies (CR 707.12a). Only a copy of an
//! instant or sorcery card is lowered: a cast copy of a permanent card
//! would resolve into a token (CR 608.3f), which is not represented.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

pub(super) fn lower(
    cx: &mut StepCx<'_>,
    effect: &ast::EffectCopyCard,
) -> Result<Instruction, Failure> {
    let copier = lower_player_ref(cx.program, cx.slots, (*effect.who).clone(), cx.context)?;
    if !copier.is_you() {
        return Err(step("copy-card", "who"));
    }
    let count = kir::Amount::fixed(i64::from(
        fixed_count(&effect.count)
            .filter(|count| *count > 0)
            .ok_or_else(|| step("copy-card", "count"))?,
    ));
    // CR 607.2a: "the exiled card" is the card the linked ability exiled;
    // "that card" is the card an earlier exile of this instruction moved.
    let (what, spells) = if crate::compose::linked_exile::read(&effect.what) {
        (
            SetExpr::LinkedExile {
                filter: kir::Pred::default(),
            },
            crate::compose::linked_exile::spell_cards(),
        )
    } else {
        match named::live(cx, &effect.what)? {
            Some(
                set @ SetExpr::Past {
                    of: kir::Past::Kept { id },
                    reached: Some(kir::ZoneExpr::Exile),
                    ..
                },
            ) => {
                let spells = named::acted_target(cx, id)
                    .and_then(|slot| cx.program.targets.iter().find(|t| t.slot == slot))
                    .is_some_and(|target| {
                        let spell =
                            |kind: &CardKind| matches!(kind, CardKind::Instant | CardKind::Sorcery);
                        (target.things.iter()).all(|kind| {
                            kind.is.0.iter().any(|atom| match atom {
                                Atom::Type { kind } => spell(kind),
                                Atom::AnyType { kinds } => kinds.iter().all(spell),
                                _ => false,
                            })
                        })
                    });
                (set, spells)
            }
            _ => return Err(step("copy-card", "what")),
        }
    };
    if !spells {
        return Err(step("copy-card", "permanent"));
    }
    Ok(cx.act(Verb::CopyCard { what, count }))
}
