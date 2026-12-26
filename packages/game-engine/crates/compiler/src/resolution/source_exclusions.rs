//! CR 109.1, 201.5, 608.2c: prove which object an "other" set excludes.
use super::{
    AbilityPaths, BlockKind, BlockResolution, Past, RefEntry, ResolvedRef, ast, entry_path,
};
use ast::{AbilityNode, ObjectRef};

/// The referent is still proved in printed field order by the block walker.
pub(crate) fn other_polarity(paths: &AbilityPaths<'_>, parent: &str) -> Option<bool> {
    match paths.node(parent)? {
        AbilityNode::Filter(filter) => filter.other,
        AbilityNode::CastFilter(filter) => filter.other,
        AbilityNode::PlayerFilter(filter) => filter.other.map(|_| true),
        AbilityNode::Object(ObjectRef::AnyTarget(target)) => target.other.map(|_| true),
        AbilityNode::VotePlayers(players) => players.other.map(|_| true),
        _ => None,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Subject<'a> {
    ObjectSet(&'a ObjectRef),
    Count(&'a ast::ObjectFilter),
}

impl<'a> Subject<'a> {
    fn at(path: &str, node: AbilityNode<'a>) -> Option<(Self, bool)> {
        let (subject, other) = match node {
            AbilityNode::Object(object) => {
                let filter = match object {
                    ObjectRef::All(set) => &set.filter,
                    ObjectRef::Each(set) => &set.filter,
                    ObjectRef::Filter(set) => &set.filter,
                    _ => return None,
                };
                (Self::ObjectSet(object), filter.other)
            }
            AbilityNode::Filter(filter) if path.ends_with("/forEach") => {
                (Self::Count(filter), filter.other)
            }
            _ => return None,
        };
        Some((subject, other?))
    }

    fn mention(self, path: &str) -> String {
        match self {
            Self::ObjectSet(_) => format!("{path}/filter/other"),
            Self::Count(_) => format!("{path}/other"),
        }
    }
}

/// CR 508.3a, 608.2c: the pump recipient and comparison must name the
/// same single attack occurrence. Neither a bare count nor a group suffices.
pub(crate) fn attack_count(paths: &AbilityPaths<'_>, refs: &[RefEntry], path: &str) -> bool {
    let Some(step) = path.strip_suffix("/forEach") else {
        return false;
    };
    if !matches!(paths.trigger("/trigger"), Some(ast::Trigger::Attacks(t)) if t.grouping.is_none())
        || !matches!(paths.effect(step), Some(ast::Effect::Pump(_)))
        || !matches!(
            paths.filter(path).and_then(|f| f.compared.as_deref()),
            Some([ast::Compared::Shares(_)])
        )
    {
        return false;
    }
    [
        format!("{step}/what"),
        format!("{path}/compared/0/with/what"),
    ]
    .iter()
    .all(|at| {
        attack_subject(refs, at)
            && (paths.event_of(at)).is_some_and(super::printed_events::attacks)
    })
}

fn attack_subject(refs: &[RefEntry], at: &str) -> bool {
    let mut entries = refs.iter().filter(|row| entry_path(row) == at);
    matches!((entries.next(),entries.next()), (Some(RefEntry::Ref(row)), None)
        if matches!(&*row.r#ref, ResolvedRef::EventObject(o) if super::object_role(&o.role) == Some(mtg_contracts::kir::EventObjectRole::Subject)))
}

/// Check every resolving "other" set or count, including those in nested
/// instructions. A spell's direct operand is owned by the operand lowerer.
///
/// The operands in `whole` are lowered without their references.
pub(super) fn proved(
    kind: BlockKind,
    ability: &ast::Ability,
    block: &BlockResolution,
    whole: &[String],
) -> bool {
    let paths = AbilityPaths::new(ability);
    paths.nodes().all(|(path, node)| {
        if ["/trigger", "/costs"].iter().any(|p| path.starts_with(p))
            || whole.iter().any(|operand| {
                path.starts_with(operand) || operand.strip_suffix("/filter") == Some(path)
            })
        {
            return true;
        }
        let Some((subject, positive)) = Subject::at(path, node) else {
            return true;
        };
        if positive
            && matches!(subject, Subject::Count(_))
            && attack_subject(&block.refs, &subject.mention(path))
        {
            return attack_count(&paths, &block.refs, path);
        }
        if positive && antecedent_excluded(block, &subject.mention(path)) {
            return true;
        }
        if kind == BlockKind::Spell {
            step_operand(path).is_some()
        } else {
            source_excluded(&paths, block, path, subject, positive)
        }
    })
}

/// CR 608.2c: the account proved the unique antecedent an "other" set
/// excludes, a target, an earlier step's objects, the permanent the source
/// is attached to or the trigger event's object, which the set's lowering excludes by name.
fn antecedent_excluded(block: &BlockResolution, mention: &str) -> bool {
    let mut entries = block
        .refs
        .iter()
        .filter(|entry| entry_path(entry) == mention);
    matches!(
        (entries.next(), entries.next()),
        (Some(RefEntry::Ref(entry)), None) if matches!(
            &*entry.r#ref,
            ResolvedRef::Target(_)
                | ResolvedRef::SpellTarget(_)
                | ResolvedRef::Past(
                    Past::Step(_) | Past::Picked(_) | Past::Rest(_) | Past::Group(_)
                )
                | ResolvedRef::EventObject(_)
                | ResolvedRef::AttachedTo(_)
        )
    )
}

/// A direct operand in the enclosing block's own instruction.
fn step_operand(path: &str) -> Option<(usize, usize, &str)> {
    let rest = path.strip_prefix("/effects/")?;
    let (sentence, rest) = rest.split_once("/steps/")?;
    let (step, field) = rest.split_once('/')?;
    if field.contains('/') {
        return None;
    }
    Some((sentence.parse().ok()?, step.parse().ok()?, field))
}

/// A unique mention names the source. A later verb may instead share the
/// preceding step's identical subject in the same sentence (CR 608.2c).
fn source_excluded(
    paths: &AbilityPaths<'_>,
    block: &BlockResolution,
    path: &str,
    subject: Subject<'_>,
    positive: bool,
) -> bool {
    let mention = subject.mention(path);
    let mut entries = block
        .refs
        .iter()
        .filter(|entry| entry_path(entry) == mention);
    match (entries.next(), entries.next()) {
        (Some(RefEntry::Ref(entry)), None) => matches!(&*entry.r#ref, ResolvedRef::Source(_)),
        (None, None) if positive => {
            let Some((sentence, step, field)) = step_operand(path) else {
                return false;
            };
            let Some(previous) = step.checked_sub(1) else {
                return false;
            };
            let previous = format!("/effects/{sentence}/steps/{previous}/{field}");
            paths
                .node(&previous)
                .and_then(|node| Subject::at(&previous, node))
                .is_some_and(|earlier| {
                    earlier == (subject, positive)
                        && source_excluded(paths, block, &previous, subject, positive)
                })
        }
        _ => false,
    }
}
