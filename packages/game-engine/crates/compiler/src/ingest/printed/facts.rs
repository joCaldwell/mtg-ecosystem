use super::{Failure, invalid, nodes::BlockNodes, tokens::Line};
use mtg_oracle_ast::printed::PrintedFact;
use std::ops::Range;

fn location(fact: &PrintedFact) -> Option<(&str, [u32; 3])> {
    macro_rules! location {
        ($item:ident) => {
            Some((&$item.at, $item.tok.0))
        };
    }
    match fact {
        PrintedFact::Exception(v) => location!(v),
        PrintedFact::Introducer(v) => location!(v),
        PrintedFact::Mention(v) => location!(v),
        PrintedFact::Optional(v) => location!(v),
        PrintedFact::Polarity(v) => location!(v),
        PrintedFact::Punct(v) => location!(v),
        PrintedFact::Quantity(v) => location!(v),
        PrintedFact::Target(v) => location!(v),
        PrintedFact::ReminderCitation(_) => None,
    }
}

pub(super) fn verify(
    facts: &[PrintedFact],
    nodes: &BlockNodes<'_>,
    lines: &[Line<'_>],
    block: Range<usize>,
) -> Result<(), Failure> {
    for (index, fact) in facts.iter().enumerate() {
        let Some((at, run)) = location(fact) else {
            continue;
        };
        let reject = |reason| invalid("P7", format!("fact {index}: {reason}"));
        let [line_index, start, end] = run.map(|v| v as usize);
        let line = lines
            .get(line_index)
            .filter(|_| block.contains(&line_index))
            .ok_or_else(|| reject("fact line lies outside its block"))?;
        line.tokens
            .get(start..end)
            .filter(|tokens| !tokens.is_empty())
            .ok_or_else(|| reject("invalid fact token run"))?;
        if at != nodes.owner(run) {
            return Err(reject("fact does not name the innermost containing node"));
        }
    }
    Ok(())
}
