//! Instruction and sentence boundaries for discourse comparisons.
use super::{index, letters, mode_split, step_of};

/// A mention's printed position: the trigger and costs, then the
/// instructions by their list indices, a condition before its
/// instructions.
pub(super) fn order(at: &str) -> (bool, Vec<usize>) {
    (
        at.starts_with("/effects/"),
        at.split('/').filter_map(|key| key.parse().ok()).collect(),
    )
}

/// CR 700.2, 608.2c: find the step inside the mode, retaining its
/// prefix so equal step indices in different modes stay distinct.
pub(in super::super) fn mode_step(path: &str) -> Option<&str> {
    let (mode, local) = mode_split(path);
    // CR 608.2d: a resolution choice also has /options/N, but its
    // alternatives are direct effects of the enclosing step. Only a
    // mode introduces its own sentence list.
    if !mode.is_empty() && !local.starts_with("/effects/") {
        return mode_step(mode.rsplit_once("/options/")?.0);
    }
    Some(&path[..mode.len() + step_of(local)?.len()])
}

/// The innermost instruction at `p`: a step, a member step, a step of a
/// trigger an instruction creates, a step of the several a replacement
/// replaces, or the instruction it performs "instead".
pub(super) fn instruction(p: &str) -> Option<&str> {
    let mut end = mode_step(p)?.len();
    loop {
        let rest = &p[end..];
        if let Some(inner) = step_of(rest) {
            end += inner.len();
        } else if let Some((_, after)) = rest.strip_prefix("/instead/").and_then(index) {
            end = p.len() - after.len();
        } else if let Some((_, member)) = rest
            .strip_prefix("/original/sequence/")
            .and_then(index)
            .and_then(|(_, sentence)| index(sentence.strip_prefix("/steps/")?))
        {
            end = p.len() - member.len();
        } else {
            return Some(&p[..end]);
        }
    }
}

/// A field of the innermost instruction itself (of the original event a
/// replacement modifies), or the object its damage recipient names.
pub(super) fn acts_on(p: &str) -> bool {
    let Some(step) = instruction(p) else {
        return false;
    };
    let rest = &p[step.len()..];
    let rest = rest.strip_prefix("/original").unwrap_or(rest);
    rest == "/to/ref" || rest.strip_prefix('/').is_some_and(letters)
}

/// CR 700.2: a path's sentence, within its mode.
pub(in super::super) fn sentence_of(p: &str) -> String {
    let (option, rest) = mode_split(p);
    option.to_owned() + &rest.split('/').take(3).collect::<Vec<_>>().join("/")
}

/// The sentence after `p`'s.
pub(super) fn next_sentence(p: &str) -> Option<String> {
    let sentence = sentence_of(p);
    let (head, n) = sentence.rsplit_once('/')?;
    Some(format!("{head}/{}", n.parse::<usize>().ok()? + 1))
}
