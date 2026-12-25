//! CR 700.3: separating objects into two piles. A pile is a subset of the
//! separated set, in place; its complement holds every other object, and
//! either may be empty (CR 700.3a-d). Who separates picks the first pile, who
//! chooses picks one of the two, and the rest of the block reads that pile and
//! the other one as a choice of objects and its rest.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::choose_object::decide;
use super::*;
use kir::{ChoiceBy, ChoiceDomain, Node};

fn reject(detail: &str) -> Failure {
    step("separate-piles", detail)
}

/// Lowers "separate [objects] into two piles" with everything after it, which
/// `rest` lowers. Returns how many of the sentence's steps it took, none when
/// `s` separates nothing.
pub(super) fn lower<'a>(
    cx: &mut StepCx<'_>,
    s: &ast::Effect,
    sentence: &ast::Sentence,
    at: usize,
    sentences: &mut std::iter::Peekable<std::slice::Iter<'a, ast::Sentence>>,
    rest: impl FnOnce(
        &mut SpellProgram,
        &mut BTreeMap<String, u32>,
        &[ast::Sentence],
    ) -> Result<(), Failure>,
) -> Result<usize, Failure> {
    let ast::Effect::SeparatePiles(split) = s else {
        return Ok(0);
    };
    reads_only(s, &["who", "what", "piles"])?;
    if [&split.piles.0, &split.piles.1]
        .iter()
        .any(|pile| pile.facing == Some(ast::EffectTurnFaceFace::Down))
    {
        return Err(reject("face_down"));
    }
    let set = separated(cx, &split.what)?;
    // "[Player] chooses one of those piles" is an instruction of its own;
    // "the pile of [player]'s choice" names the player where it is read.
    let mut steps = &sentence.steps[at + 1..];
    let mut chooser: Option<&ast::PlayerRef> = None;
    if let [choice @ ast::Effect::ChoosePile(pile), later @ ..] = steps {
        reads_only(choice, &["who"])?;
        chooser = Some(&*pile.who);
        steps = later;
    } else if steps.is_empty()
        && let Some(next) = sentences.peek()
        && let [choice @ ast::Effect::ChoosePile(pile)] = next.steps.as_slice()
        && next.condition.is_none()
        && next.bindings.is_none()
    {
        reads_only(choice, &["who"])?;
        chooser = Some(&*pile.who);
        sentences.next();
    }
    let chooser = chooser
        .or_else(|| steps.iter().find_map(pile_chooser))
        .or_else(|| (sentences.clone().flat_map(|next| &next.steps)).find_map(pile_chooser));
    let chooser = chooser.ok_or_else(|| reject("chooser"))?;
    let node = named_by(cx, &split.who, |cx, separator| {
        let first = cx.vars.bind();
        let body = named_by(cx, chooser, |cx, player| {
            let pile = cx.vars.bind();
            let scope = crate::operands::open_choice(
                pile.id(),
                crate::operands::Named::Objects(crate::operands::ChosenObjects {
                    rest: Some(set.clone()),
                    pile: true,
                    ..Default::default()
                }),
                false,
            );
            let body = choices::enclosed(cx, steps, sentences, rest)?;
            if !scope.read() {
                return Err(reject("missing_disposition"));
            }
            Ok(Node::Choose {
                var: pile.id(),
                chooser: ChoiceBy::decision(player),
                domain: ChoiceDomain::Pile {
                    set: set.clone(),
                    first: first.id(),
                },
                body: Box::new(match <[Node; 1]>::try_from(body) {
                    Ok([node]) => node,
                    Err(nodes) => Node::Seq(nodes),
                }),
                keep: None,
            })
        })?;
        Ok(Node::Choose {
            var: first.id(),
            chooser: ChoiceBy::decision(separator),
            domain: ChoiceDomain::Objects {
                minimum: Amount::fixed(0),
                maximum: Amount::Count { set: set.clone() },
                set: set.clone(),
            },
            body: Box::new(body),
            keep: None,
        })
    })?;
    let source_block = cx.source_block;
    (cx.program.instructions).push(Instruction::Kernel { node, source_block });
    Ok(sentence.steps.len() - at)
}

/// Who "the pile of [player]'s choice" in `effect` names.
fn pile_chooser(effect: &ast::Effect) -> Option<&ast::PlayerRef> {
    let mut chooser = None;
    effect.visit_operands(|_, node| {
        if let ast::AbilityNode::Object(ast::ObjectRef::Variant(pile)) = node
            && let ast::ObjectRefVariant::Choice(choice) = pile.as_ref()
        {
            chooser = chooser.or(Some(&*choice.who));
        }
    });
    chooser
}

/// `body` for the one player `who` names, chosen first when it is an opponent.
fn named_by(
    cx: &mut StepCx<'_>,
    who: &ast::PlayerRef,
    body: impl FnOnce(&mut StepCx<'_>, PlayerExpr) -> Result<Node, Failure>,
) -> Result<Node, Failure> {
    if matches!(who, ast::PlayerRef::AnOpponent(_)) {
        return decide(cx, who, None, body);
    }
    let player = pilot_player(cx, who)?;
    body(cx, player)
}

/// The set to separate: the cards just revealed, or the permanents or
/// graveyard cards the instruction names.
fn separated(cx: &mut StepCx<'_>, what: &ast::ObjectRef) -> Result<SetExpr, Failure> {
    match what {
        ast::ObjectRef::Them(_) => {}
        ast::ObjectRef::That(that)
            if that.plural.is_some()
                && that.filter.cls == Some(ast::ObjectFilterCls::Card)
                && crate::operands::lower_card_filter(&that.filter)?.is_empty() => {}
        ast::ObjectRef::All(all) if all.filter.zone.is_some() => {
            let owner = referent::zone_owner(cx, &all.filter)?;
            return graveyard_filter(cx, &all.filter, owner)?.ok_or_else(|| reject("zone"));
        }
        ast::ObjectRef::All(_) => return pilot_board_set(cx, what, None),
        _ => return Err(reject("whole_reveal")),
    }
    let (var, _) = crate::references::inspection(what).ok_or_else(|| reject("inspection"))?;
    Ok(SetExpr::Revealed {
        var,
        filter: Pred::default(),
        except: None,
    })
}
