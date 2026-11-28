//! Resolving keyword actions (CR 701.14, 701.16, 701.34, 701.36).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;

pub(super) fn lower(
    cx: &mut StepCx<'_>,
    action: ast::EffectVariant52Action,
    who: &ast::PlayerRef,
    times: Option<&ast::Amount>,
) -> Result<Instruction, Failure> {
    if !matches!(who, ast::PlayerRef::You(_)) || times.is_some() {
        return Err(step(
            "keyword-action",
            &format!("{}:actor_or_count", action.as_str()),
        ));
    }
    let player = PlayerExpr::you(cx.context);
    use ast::EffectVariant52Action as Action;
    let node = match action {
        Action::Investigate => kir::Node::Do(Verb::CreateTokens {
            controller: player,
            count: Amount::fixed(1),
            token: kir::TokenSpec::Predefined {
                kind: PredefinedToken::Clue,
            },
            tapped: false,
        }),
        Action::Populate => kir::Node::ChooseSubjects {
            from: kir::ChoiceSubjects::Objects {
                set: SetExpr::battlefield(Pred(vec![
                    Atom::Type {
                        kind: CardKind::Creature,
                    },
                    Atom::ControlledBy { player },
                    Atom::Token,
                ])),
            },
            action: kir::SubjectChoiceAction::CopyToken,
        },
        Action::Proliferate => kir::Node::ChooseSubjects {
            from: kir::ChoiceSubjects::CounterHolders,
            action: kir::SubjectChoiceAction::AddExistingCounters { amount: 1 },
        },
    };
    Ok(Instruction::Kernel {
        source_block: cx.source_block,
        node,
    })
}

pub(super) fn fight(
    cx: &mut StepCx<'_>,
    a: &ast::ObjectRef,
    b: &ast::ObjectRef,
) -> Result<Instruction, Failure> {
    let first = if matches!(a, ast::ObjectRef::It(_) | ast::ObjectRef::That(_)) {
        // CR 608.2c, 701.14a: the announced creature the pronoun names.
        let object = match antecedent::permanent(cx, a) {
            Ok(object @ kir::Ref::Target { .. }) => object,
            _ => return Err(step("fight", "ambiguous first participant")),
        };
        let previous = cx
            .program
            .instructions
            .last()
            .filter(|i| i.source_block() == cx.source_block)
            .and_then(Instruction::verb);
        if !matches!(previous,
            Some(Verb::ModifyUntil { what: SetExpr::One { object: prior }, .. }
                | Verb::PutCounters { on: SetExpr::One { object: prior }, .. }) if *prior == object)
        {
            return Err(step(
                "fight",
                "first participant has no preceding creature effect",
            ));
        }
        object
    } else {
        fighter(cx, a)?
    };
    let second = fighter(cx, b)?;
    Ok(cx.act(Verb::Fight { first, second }))
}

fn fighter(cx: &mut StepCx<'_>, object: &ast::ObjectRef) -> Result<kir::Ref, Failure> {
    match object {
        ast::ObjectRef::Target(target) => {
            // CR 102.3: in these free-for-all profiles every other player is
            // an opponent. Both forms use the same live controller predicate.
            let mut target = target.clone();
            if target.filter.control == Some(ast::ObjectFilterControl::NotYou) {
                target.filter.control = Some(ast::ObjectFilterControl::Opponent);
            }
            Ok(kir::Ref::Target {
                slot: bind_creature_target(cx.program, cx.slots, &ast::ObjectRef::Target(target))?,
            })
        }
        ast::ObjectRef::SelfObject(_) if cx.context != Context::Spell => Ok(kir::Ref::Source),
        ast::ObjectRef::This(this) if this.noun == "creature" && cx.context != Context::Spell => {
            Ok(kir::Ref::Source)
        }
        _ => Err(step("fight", "participant")),
    }
}
