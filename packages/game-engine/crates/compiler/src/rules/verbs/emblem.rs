//! "Gets an emblem with ..." (CR 114.1-114.4).
use super::*;
use crate::rules::statics::QuotedAbility;
use mtg_contracts::FunctioningZone;

/// CR 114.1, 114.4: the denoted player gets an emblem whose abilities are
/// the quoted ones, functioning from the command zone. Each ability is a
/// quoted triggered or static ability, lowered at the block's site
/// (`compose::resolving_quoted`); any other ability is refused by name.
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
pub(super) fn lower(
    cx: &mut StepCx<'_>,
    step_ast: &ast::EffectGetEmblem,
) -> Result<Instruction, Failure> {
    let player = cx.doer(&step_ast.who)?;
    let (mut triggered, mut statics) = (vec![], vec![]);
    for ability in &step_ast.abilities {
        let ast::GainedAbility::Quoted(quote) = ability else {
            return Err(step("get-emblem", "ability:unquoted"));
        };
        match crate::compose::resolving_quoted(&quote.ability)? {
            QuotedAbility::Triggered(mut a) => {
                a.functioning_zone = FunctioningZone::Command;
                triggered.push(a);
            }
            // CR 604.3a: only the effect creating a token grants it a
            // characteristic-defining ability.
            QuotedAbility::Static(lowered) => {
                for mut a in lowered {
                    if matches!(a.effect, kir::StaticEffect::DefinePowerToughness { .. }) {
                        return Err(step("get-emblem", "ability:characteristic-pt"));
                    }
                    a.functioning_zone = FunctioningZone::Command;
                    statics.push(a);
                }
            }
            QuotedAbility::Activated(_) | QuotedAbility::Mana(_) => {
                return Err(step("get-emblem", "ability:activated"));
            }
        }
    }
    Ok(cx.act(Verb::CreateEmblem {
        player,
        triggered,
        statics,
    }))
}

/// CR 701.54a: the action gives The Ring as it starts and completes outside
/// the mandatory choice, even when there are no legal objects.
pub(super) fn tempt(cx: &StepCx<'_>) -> Instruction {
    use kir::{ChoiceBy, ChoiceDomain, MarkChange, MarkHolder, MarkName, Node};
    let acting = cx.vars.bind();
    let chosen = cx.vars.bind();
    let var = chosen.id();
    let you = PlayerExpr::you(cx.context);
    let mut filter = Pred::creatures();
    filter.0.push(Atom::ControlledBy {
        player: you.clone(),
    });
    let choose = Node::Choose {
        var,
        chooser: ChoiceBy::decision(you),
        domain: ChoiceDomain::Objects {
            set: SetExpr::battlefield(filter),
            minimum: Amount::fixed(1),
            maximum: Amount::fixed(1),
            together: None,
        },
        body: Box::new(Node::Do(Verb::Mark {
            on: MarkHolder::Objects(SetExpr::Pool {
                pool: Ref::BoundVar { id: var },
            }),
            name: MarkName::RingBearer,
            change: MarkChange::Give,
        })),
        keep: None,
    };
    Instruction::Kernel {
        source_block: cx.source_block,
        node: Node::Perform {
            actor: acting.id(),
            participant: Ref::controller(cx.context),
            action: kir::KeywordAction::Tempt,
            body: Box::new(choose),
        },
    }
}
