//! CR 608.2c/h, 701.9c, 701.17c: a printed "discarded/milled/exiled/
//! returned this way" selects the actual card result of a unique earlier
//! local action.
//! "Drawn this way" reads only the number drawn (CR 121.2, 400.2).
//! "Put into [a player's] graveyard this way" can read the public results of
//! a single mill addressed to that player, constrained to that destination.
//! Competing producers, different players, other destinations and
//! characteristic tests on draws reject.
//! CR 400.7j, 608.2c: a pronoun immediately following a public move names
//! the actual new incarnation when the block account resolved it to that
//! move's result. A found land stays bound across the shuffle. A
//! pronoun following token creation names every token that
//! step created. An explicit "exiled this way" names
//! the unique earlier exile in its sequence. A singular mention needs a
//! single-object producer.
//! CR 608.2c: a quantity mention reads the event or the actual of the
//! producing instruction named by the block account.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

/// An unqualified mention of a card, with no characteristic or relation.
pub(super) fn bare_card_filter(filter: &ast::ObjectFilter) -> bool {
    filter.cls == Some(ast::ObjectFilterCls::Card)
        && crate::operands::present_fields(filter) == ["cls"]
}

/// An unqualified mention of a permanent or of a creature.
fn bare_permanent_filter(filter: &ast::ObjectFilter) -> bool {
    match crate::operands::present_fields(filter).as_slice() {
        ["cls"] => filter.cls == Some(ast::ObjectFilterCls::Permanent),
        ["types"] => matches!(filter.types.as_deref(), Some([kind]) if kind == "creature"),
        _ => false,
    }
}

/// A land result needs a land-producing step, proved at its recipient.
pub(crate) fn land_mention(object: &ast::ObjectRef) -> Option<bool> {
    let ast::ObjectRef::That(mention) = object else {
        return None;
    };
    (present_fields(&mention.filter) == ["types"]
        && matches!(mention.filter.types.as_deref(), Some([kind]) if kind == "land"))
    .then_some(mention.plural.is_some())
}

/// A direct result mention, classified by printed number and noun.
pub(crate) fn movement_mention(object: &ast::ObjectRef, zone: kir::ResultZone) -> Option<bool> {
    use ast::ObjectRefCopyResultNumber::Plural;
    use ast::ObjectRelationEventResultEvent::Exile;
    use ast::ObjectRelationEventResultScope::{Contextual, ThisWay};

    match object {
        ast::ObjectRef::It(_) => Some(false),
        ast::ObjectRef::Them(_) => Some(true),
        ast::ObjectRef::That(mention)
            if zone == kir::ResultZone::Exile && bare_card_filter(&mention.filter) =>
        {
            Some(mention.plural.is_some())
        }
        // CR 110.1: the new permanent ("that permanent", "those creatures").
        ast::ObjectRef::That(mention)
            if zone == kir::ResultZone::Battlefield && bare_permanent_filter(&mention.filter) =>
        {
            Some(mention.plural.is_some())
        }
        ast::ObjectRef::Related(mention)
            if zone == kir::ResultZone::Exile
                && matches!(&*mention.relation, ast::ObjectRelation::EventResult(event)
                    if event.event == Exile && matches!(event.scope, Contextual | ThisWay)
                        && event.who.is_none() && event.period.is_none())
                && bare_card_filter(&mention.filter) =>
        {
            Some(mention.number == Plural)
        }
        _ => None,
    }
}

/// A producing step the block account named ([`result_producer`]).
pub(super) struct ResultProducer<'a> {
    /// The program instruction that holds it.
    pub(super) index: usize,
    /// Its member index in the sequence it was joined into, if joined.
    pub(super) member: Option<usize>,
    pub(super) node: &'a kir::Node,
    /// The members of that sequence before and after it.
    pub(super) earlier: &'a [kir::Node],
    pub(super) later: &'a [kir::Node],
    /// The producer's own shuffle follows it (CR 701.23a, 608.2c).
    pub(super) shuffled: bool,
}

impl ResultProducer<'_> {
    /// The step index a `Ref::StepResult` or result set names it by.
    pub(super) fn step(&self) -> Result<u32, Failure> {
        u32::try_from(self.member.unwrap_or(0)).map_err(|_| operand("result", "member_index"))
    }
}

/// CR 400.7j, 608.2c: the one proof of which step produced the result the
/// block account named at `step`, an archive path. A selection names the
/// step that encloses it; objects and quantities name the step itself.
/// The step is an instruction of its own, or a member of the sequence it
/// was joined into, in this block and above the floor. Only its own
/// trailing instruction may follow it: none, or a search's own shuffle.
/// Every result reader starts here and keeps its own read rules; a reader
/// that accepts the producer joins it with [`claim`]. `None` when the
/// account names no such step.
pub(super) fn result_producer<'a>(
    cx: &'a StepCx<'_>,
    step: &str,
    role: crate::resolution::vocabulary::StepResultRole,
) -> Option<ResultProducer<'a>> {
    producer_past(cx, step, role, |_| false)
}

/// [`result_producer`], where instructions of the same block that `passes`
/// admits may also stand between an unjoined producer and its reader.
fn producer_past<'a>(
    cx: &'a StepCx<'_>,
    step: &str,
    role: crate::resolution::vocabulary::StepResultRole,
    passes: impl Fn(&kir::Node) -> bool,
) -> Option<ResultProducer<'a>> {
    use crate::resolution::vocabulary::StepResultRole;

    let (index, member) = match crate::references::member_enclosing(step) {
        Some((index, member)) => (index, Some(member)),
        None => {
            let own = match role {
                StepResultRole::Objects | StepResultRole::Quantity => {
                    crate::references::instruction_of(step)
                }
                StepResultRole::Selection => crate::references::instruction_enclosing(step),
                _ => None,
            };
            (own?, None)
        }
    };
    let instructions = &cx.program.instructions;
    let instruction @ Instruction::Kernel { node, .. } = instructions.get(index)?;
    if index < cx.floor.instructions || instruction.source_block() != cx.source_block {
        return None;
    }
    let (node, earlier, later): (_, &[kir::Node], &[kir::Node]) = match (member, node) {
        (None, node) => (node, &[], &[]),
        (Some(at), kir::Node::Seq(nodes)) => (nodes.get(at)?, &nodes[..at], &nodes[at + 1..]),
        _ => return None,
    };
    let shuffled = match &instructions[index + 1..] {
        [] => false,
        [shuffle]
            if shuffle.source_block() == cx.source_block
                && matches!(
                    (node.verb(), shuffle.verb()),
                    (Some(Verb::Search { player, .. }), Some(Verb::Shuffle { player: actor }))
                        if actor == player
                ) =>
        {
            true
        }
        between
            if between.iter().all(|passed| {
                let Instruction::Kernel { node, .. } = passed;
                passed.source_block() == cx.source_block
                    && passes(node)
                    && (member.is_none() || matches!(node, kir::Node::Delayed { .. }))
            }) =>
        {
            false
        }
        _ => return None,
    };
    Some(ResultProducer {
        index,
        member,
        node,
        earlier,
        later,
        shuffled,
    })
}

/// CR 608.2c: the reader reads the producer at `index` and joins it.
/// `false` when the step already reads another producer.
pub(super) fn claim(cx: &mut StepCx<'_>, index: usize) -> bool {
    if cx.result_from.is_some_and(|prior| prior != index) {
        return false;
    }
    cx.result_from = Some(index);
    true
}

/// The step result the block account resolved `object` to.
pub(super) fn account_step_result(
    object: &ast::ObjectRef,
) -> Option<crate::resolution::vocabulary::ResolvedRefStepResult> {
    crate::references::step_result(object)
}

/// CR 608.2c: the objects an earlier instruction of the block acted on or
/// made, when the block account resolved `object` to them. The producing
/// instruction must be the one lowered just before; any other referent is
/// the account's answer for the operand's own lowering (`None`).
///
/// - A public move's result is its new incarnations (CR 400.7j): a set of
///   live successors in the move's destination.
/// - Created tokens are the step's recorded objects, however many a
///   replacement made (CR 111.1, 614.1).
///
/// A singular mention needs a single-object producer.
pub(super) fn step_result(
    cx: &mut StepCx<'_>,
    object: &ast::ObjectRef,
) -> Result<Option<(SetExpr, Option<Ref>)>, Failure> {
    let instructions = &cx.program.instructions;
    let start = cx.floor.instructions;
    let Some((index, previous)) = instructions.iter().enumerate().next_back() else {
        return Ok(None);
    };
    if index < start || previous.source_block() != cx.source_block {
        return Ok(None);
    }
    let index = if matches!(object, ast::ObjectRef::Related(_)) {
        if movement_mention(object, kir::ResultZone::Exile).is_none() {
            return Ok(None);
        }
        exile_producer(cx)?
    } else {
        picked_exile(cx, object).unwrap_or(index)
    };
    let Some(produced) = instructions[index].verb().and_then(Produced::of) else {
        return Ok(None);
    };
    let plural = match produced.read {
        Read::Live(zone) => movement_mention(object, zone),
        Read::Recorded => recorded_mention(object),
    };
    let Some(plural) = plural else {
        return Ok(None);
    };
    // CR 608.2c: a pronoun names the step's objects only when the block
    // account resolved it to them; any other referent is the account's
    // answer for the operand's own lowering.
    if !matches!(object, ast::ObjectRef::Related(_))
        && !names_result(cx, object, index, produced.selected)
    {
        return Ok(None);
    }
    let single = produced.single
        || (matches!(produced.read, Read::Live(kir::ResultZone::Exile))
            && instructions[index]
                .verb()
                .is_some_and(|verb| moves_one_pick(instructions, verb)));
    if single == plural {
        return Err(operand("result", "movement_cardinality"));
    }
    if cx.result_from.is_some_and(|prior| prior != index) {
        return Err(operand("result", "multiple_projections"));
    }
    cx.result_from = Some(index);
    let set = match produced.read {
        Read::Live(zone) => SetExpr::LiveResult {
            step: 0,
            zone,
            filter: kir::Pred::default(),
        },
        Read::Recorded => SetExpr::Pool {
            pool: Ref::StepResult {
                step: 0,
                role: kir::StepRole::Objects,
            },
        },
    };
    Ok(Some((set, produced.object)))
}

/// The instruction the account names by `object`, when only the rest of its
/// pick stands between them: "Exile one of them face down and put the rest
/// on the bottom. You may cast that card."
fn picked_exile(cx: &StepCx<'_>, object: &ast::ObjectRef) -> Option<usize> {
    let index = crate::references::instruction_of(&account_step_result(object)?.step)?;
    let (_, rest) = cx.program.instructions.get(index..)?.split_first()?;
    rest.iter()
        .all(|Instruction::Kernel { node, .. }| rest_of_pick(cx, index, node))
        .then_some(index)
}

/// Whether `node` moves the cards left by the pick instruction `index` moved.
fn rest_of_pick(cx: &StepCx<'_>, index: usize, node: &kir::Node) -> bool {
    matches!(
        (cx.program.instructions[index].verb(), node.verb()),
        (
            Some(Verb::Move { what: SetExpr::Revealed { var, .. }, .. }),
            Some(Verb::Move { what: SetExpr::Revealed { except, .. }, .. }),
        ) if *except == Some(*var)
    )
}

/// CR 608.2d: whether `verb` moves the cards of a choice of at most one, or
/// the one card looked at on one library.
fn moves_one_pick(instructions: &[Instruction], verb: &Verb) -> bool {
    let Verb::Move {
        what: SetExpr::Revealed { var, .. },
        ..
    } = verb
    else {
        return false;
    };
    instructions.iter().any(|Instruction::Kernel { node, .. }| {
        let (bound, maximum) = match node {
            kir::Node::Choose {
                var,
                domain: kir::ChoiceDomain::Objects { maximum, .. },
                ..
            } => (var, maximum),
            kir::Node::Inspect {
                var,
                source:
                    kir::InspectSource::LibraryTop {
                        player,
                        count,
                        until: None,
                    },
                ..
            } if *player != PlayerExpr::EachPlayer && !player.is_opponents_of_you() => (var, count),
            _ => return false,
        };
        bound == var && maximum.as_fixed() == Some(&Quantity::from(1))
    })
}

/// The one earlier instruction of this block that exiled cards.
fn exile_producer(cx: &StepCx<'_>) -> Result<usize, Failure> {
    let instructions = &cx.program.instructions;
    let start = cx.floor.instructions;
    let base = instructions[start..]
        .iter()
        .rposition(|instruction| instruction.source_block() != cx.source_block)
        .map_or(start, |index| start + index + 1);
    Ok(base
        + producer(
            instructions[base..]
                .iter()
                .map(|Instruction::Kernel { node, .. }| node),
            ResultFamily::Exile,
        )?)
}

/// CR 406.2, 608.2c: the cards this block's one exile put in exile that a
/// cast among them left there ("the rest", "the exiled cards that weren't
/// cast this way"), and whether they came from your own library. The cast
/// is the step lowered just before, and names that exile. `None` for any
/// other object.
pub(super) fn uncast_exiled(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
) -> Result<Option<(SetExpr, bool)>, Failure> {
    if crate::references::remainder(what).is_none() && !exile::uncast_cards(what) {
        return Ok(None);
    }
    let Some((index, last)) = cx.program.instructions.iter().enumerate().next_back() else {
        return Ok(None);
    };
    if index < cx.floor.instructions || last.source_block() != cx.source_block {
        return Ok(None);
    }
    let Instruction::Kernel {
        node: kir::Node::Seq(nodes),
        ..
    } = last
    else {
        return Ok(None);
    };
    let Some(kir::Node::Do(Verb::Play {
        what:
            SetExpr::LiveResult {
                step,
                zone: kir::ResultZone::Exile,
                ..
            },
        ..
    })) = nodes.last()
    else {
        return Ok(None);
    };
    let step = *step;
    // "This way" and "the rest" name every card exiled, so the cast's exile
    // must be the block's only one.
    let mut exiles = 0;
    for Instruction::Kernel { node, source_block } in
        &cx.program.instructions[cx.floor.instructions..]
    {
        if *source_block == cx.source_block {
            kir::visit_verbs(node, &mut |verb| {
                exiles += usize::from(ResultFamily::Exile.produces(verb));
            });
        }
    }
    if exiles != 1 {
        return Err(operand("result", "ambiguous_event_result"));
    }
    let own = matches!(
        nodes.get(step as usize).and_then(kir::Node::verb),
        Some(Verb::ExileLibraryTop { player, .. }) if player.is_you()
    );
    if !claim(cx, index) {
        return Err(operand("result", "multiple_projections"));
    }
    Ok(Some((
        SetExpr::LiveResult {
            step,
            zone: kir::ResultZone::Exile,
            filter: kir::Pred::default(),
        },
        own,
    )))
}

/// CR 406.2, 608.2c: "each player puts ... all cards they exiled this way":
/// the cards still in exile that this block's one exile moved there, when
/// "they" names `who` and that exile was "each player" exiling their own
/// cards. `None` when `filter` is not that mention.
pub(super) fn exiled_by_each(
    cx: &mut StepCx<'_>,
    who: &ast::PlayerRef,
    filter: &ast::ObjectFilter,
) -> Result<Option<SetExpr>, Failure> {
    use ast::ObjectRelationEventResultEvent::Exile;
    use ast::ObjectRelationEventResultScope::ThisWay;

    let Some(ast::ObjectRelation::EventResult(relation)) = filter.relation.as_deref() else {
        return Ok(None);
    };
    let (Exile, ThisWay, Some(they), None) = (
        relation.event,
        relation.scope,
        relation.who.as_deref(),
        &relation.period,
    ) else {
        return Ok(None);
    };
    let same = matches!(who, ast::PlayerRef::EachPlayer(_))
        && crate::references::player(they)
            .zip(crate::references::player_path(who))
            .is_some_and(|(they, who)| they.names_member(&who));
    if !same || present_fields(filter) != ["cls", "relation"] {
        return Err(operand("result", "qualified_event_result"));
    }
    let index = exile_producer(cx)?;
    if !crate::references::each_player_performs(index) || !claim(cx, index) {
        return Err(operand("result", "qualified_event_result"));
    }
    Ok(Some(SetExpr::LiveResult {
        step: 0,
        zone: kir::ResultZone::Exile,
        filter: kir::Pred::default(),
    }))
}

/// CR 400.7j, 608.2c: a permanent named by the block account, even
/// across a shuffle or after the preceding moves joined into one Seq.
pub(super) fn battlefield_result(
    cx: &mut StepCx<'_>,
    object: &ast::ObjectRef,
) -> Result<Option<SetExpr>, Failure> {
    battlefield_result_if(cx, object, |_| true, false)
}

/// CR 611.2a: the recipient of an unstated-duration effect is one moved
/// permanent or one created token, also past what earlier sentences made
/// last for it: its granted abilities and a delayed trigger (CR 608.2c).
pub(super) fn lasting_entry_result(
    cx: &mut StepCx<'_>,
    object: &ast::ObjectRef,
) -> Result<Option<SetExpr>, Failure> {
    battlefield_result_if(cx, object, one_entry, true)
}

fn one_entry(verb: &Verb) -> bool {
    match verb {
        Verb::Move { .. } => true,
        Verb::CreateTokens { parts, .. } => kir::single_token(parts),
        _ => false,
    }
}

fn battlefield_result_if(
    cx: &mut StepCx<'_>,
    object: &ast::ObjectRef,
    accepts: impl FnOnce(&Verb) -> bool,
    past_lasting: bool,
) -> Result<Option<SetExpr>, Failure> {
    let Some(path) = crate::references::objects_step(object) else {
        return Ok(None);
    };
    let Some(producer) = producer_past(
        cx,
        &path,
        crate::resolution::vocabulary::StepResultRole::Objects,
        |node| past_lasting && matches!(node, kir::Node::Delayed { .. }),
    ) else {
        return Ok(None);
    };
    let Some(verb) = producer.node.verb() else {
        return Ok(None);
    };
    // A search run consumes the printed move and emits its own shuffle;
    // a move or token creation is followed by nothing.
    let lasting = |node: &kir::Node| matches!(node.verb(), Some(Verb::Continuous(_)));
    if !(producer.later.iter()).all(|node| past_lasting && lasting(node))
        || !accepts(verb)
        || !kir::battlefield_producer(verb, producer.earlier)
        || matches!(verb, Verb::Search { .. }) != producer.shuffled
    {
        return Ok(None);
    }
    let (index, step) = (producer.index, producer.step()?);
    let single = match verb {
        Verb::CreateTokens { parts, .. } => kir::single_token(parts),
        _ => true,
    };
    let plural = match object {
        ast::ObjectRef::It(_) => false,
        ast::ObjectRef::Them(_) => true,
        ast::ObjectRef::That(mention)
            if present_fields(&mention.filter) == ["cls"]
                && (mention.filter.cls == Some(ast::ObjectFilterCls::Permanent)
                    || (mention.filter.cls == Some(ast::ObjectFilterCls::Token)
                        && matches!(verb, Verb::CreateTokens { .. }))) =>
        {
            mention.plural.is_some()
        }
        ast::ObjectRef::That(mention)
            if present_fields(&mention.filter) == ["types"]
                && matches!(mention.filter.types.as_deref(), Some([kind]) if kind == "creature")
                && matches!(verb, Verb::Move { what: SetExpr::One { object: Ref::Target { slot } }, .. }
                    if cx.program.targets.get(*slot as usize).is_some_and(TargetSpec::graveyard_creature)) =>
        {
            mention.plural.is_some()
        }
        _ if matches!(verb, Verb::Search { search, .. }
            if search.filter.0.contains(&Atom::Type { kind: CardKind::Land })) =>
        {
            land_mention(object).ok_or_else(|| operand("result", "battlefield_noun"))?
        }
        _ => return Err(operand("result", "battlefield_noun")),
    };
    if single == plural {
        return Err(operand("result", "movement_cardinality"));
    }
    if !claim(cx, index) {
        return Err(operand("result", "multiple_projections"));
    }
    Ok(Some(SetExpr::LiveResult {
        step,
        zone: kir::ResultZone::Battlefield,
        filter: Pred::default(),
    }))
}

/// CR 608.2c: "those creatures" after a step that acted on a board set
/// without moving it names exactly the permanents that step acted on. The
/// set is read once, as the step begins ([`kir::Node::BindObjects`]). The
/// step and every later reader act on that snapshot; each reader joins its
/// body ([`join_instructions`]), so each must follow the step or the
/// reader before it directly.
pub(super) fn acted_selection(
    cx: &mut StepCx<'_>,
    object: &ast::ObjectRef,
) -> Result<Option<SetExpr>, Failure> {
    use crate::resolution::vocabulary::StepResultRole;

    if recorded_mention(object) != Some(true) {
        return Ok(None);
    }
    let Some(result) = account_step_result(object).filter(|r| r.role == StepResultRole::Selection)
    else {
        return Ok(None);
    };
    acted_result(cx, &result)
}

/// CR 608.2c: the battlefield set the instruction lowered just before
/// acted on ("put a counter on each creature you control"), which a later
/// step of the block reads as the objects it acted on: the producer binds
/// that set once and acts on the bound pool.
fn acted_result(
    cx: &mut StepCx<'_>,
    result: &crate::resolution::vocabulary::ResolvedRefStepResult,
) -> Result<Option<SetExpr>, Failure> {
    // A joined step is a member of the snapshot's body.
    let Some(index) = crate::references::instruction_enclosing(&result.step)
        .or_else(|| crate::references::member_enclosing(&result.step).map(|(index, _)| index))
    else {
        return Ok(None);
    };
    let len = cx.program.instructions.len();
    let Some(Instruction::Kernel { node, source_block }) = cx.program.instructions.get_mut(index)
    else {
        return Ok(None);
    };
    if index < cx.floor.instructions || *source_block != cx.source_block {
        return Ok(None);
    }
    let pool = |id| SetExpr::Pool {
        pool: Ref::BoundVar { id },
    };
    if node.tap_choice().is_some() && index + 1 == len && result.step.ends_with("/what") {
        if !claim(cx, index) {
            return Err(operand("result", "multiple_projections"));
        }
        return Ok(Some(SetExpr::Pool {
            pool: Ref::StepResult {
                step: 0,
                role: kir::StepRole::Objects,
            },
        }));
    }
    if let Some(id) = cx.vars.named(&result.step) {
        if !matches!(node, kir::Node::BindObjects { var, .. } if *var == id) {
            return Err(operand("result", "selection_snapshot"));
        }
        if index + 1 != len {
            return Err(operand("result", "selection_scope"));
        }
        if !claim(cx, index) {
            return Err(operand("result", "multiple_projections"));
        }
        return Ok(Some(pool(id)));
    }
    let kir::Node::Do(verb) = node else {
        return Ok(None);
    };
    let field = match verb {
        Verb::PutCounters { .. } => "/on",
        Verb::Tap { .. } | Verb::Untap { .. } | Verb::DesignateObjects { .. } => "/what",
        Verb::Damage { .. } => "/to/ref",
        _ => return Ok(None),
    };
    let named_step = result
        .step
        .strip_suffix(field)
        .is_some_and(|step| crate::references::instruction_of(step) == Some(index));
    let Some(
        set @ SetExpr::Matching {
            zone: kir::ZoneExpr::Battlefield,
            ..
        },
    ) = verb.acted_set_mut().filter(|_| named_step)
    else {
        return Ok(None);
    };
    if index + 1 != len {
        return Err(operand("result", "selection_scope"));
    }
    let bound = cx.vars.bind();
    bound.name(&result.step);
    let id = bound.hold();
    let set = std::mem::replace(set, pool(id));
    let producer = std::mem::replace(node, kir::Node::Seq(Vec::new()));
    *node = kir::Node::BindObjects {
        var: id,
        set,
        body: Box::new(kir::Node::Seq(vec![producer])),
    };
    if !claim(cx, index) {
        return Err(operand("result", "multiple_projections"));
    }
    Ok(Some(pool(id)))
}

/// CR 111.1, 608.2c: the token step a host mention names when earlier
/// steps that read the same tokens were joined after it ("create a
/// token. Put X counters on it and attach this to it"). Returns the
/// token step's index in the joined sequence.
pub(super) fn joined_token(
    cx: &mut StepCx<'_>,
    object: &ast::ObjectRef,
) -> Result<Option<u32>, Failure> {
    use crate::resolution::vocabulary::StepResultRole;

    let Some(result) = account_step_result(object).filter(|r| r.role == StepResultRole::Objects)
    else {
        return Ok(None);
    };
    let Some(producer) = result_producer(cx, &result.step, result.role) else {
        return Ok(None);
    };
    let Some(Verb::CreateTokens { parts, .. }) = producer.node.verb() else {
        return Ok(None);
    };
    let step = producer.step()?;
    // Only readers of these tokens follow them in the sequence.
    if producer.member.is_none()
        || !producer.later.iter().all(|member| {
            kir::step_reads(member)
                .is_some_and(|reads| reads == std::collections::BTreeSet::from([step]))
        })
    {
        return Ok(None);
    }
    if recorded_mention(object) != Some(!kir::single_token(parts)) {
        return Err(operand("result", "movement_cardinality"));
    }
    if !claim(cx, producer.index) {
        return Err(operand("result", "multiple_projections"));
    }
    Ok(Some(step))
}

/// CR 608.2h: the lexical pool counted at the account's operand.
pub(super) fn counted_group(cx: &StepCx<'_>, object: &ast::ObjectRef) -> Option<SetExpr> {
    use crate::resolution::{RefEntry, ResolvedRef, StepResultRole};
    let RefEntry::Ref(row) = crate::references::object(object)?.entry else {
        return None;
    };
    let ResolvedRef::StepResult(result) = *row.r#ref else {
        return None;
    };
    if result.role != StepResultRole::Group {
        return None;
    }
    Some(SetExpr::Pool {
        pool: Ref::BoundVar {
            id: cx.vars.named(&result.step)?,
        },
    })
}

/// CR 207.2c, 611.2c: a later paragraph can read a whole continuous
/// capture. Composition joins the conditional readers after wrapping them.
pub(super) fn linked_capture(
    cx: &StepCx<'_>,
    resolved: Option<crate::references::Resolved>,
) -> Option<SetExpr> {
    use crate::resolution::{RefEntry, ResolvedRef, StepResultRole};
    let RefEntry::Ref(row) = resolved?.entry else {
        return None;
    };
    let ResolvedRef::LinkedResult(link) = *row.r#ref else {
        return None;
    };
    let producer = cx.program.instructions.first()?;
    (link.role == StepResultRole::Group
        && link.step == "/effects/0/steps/0/what"
        && link.block == i64::from(producer.source_block())
        && producer.source_block() < cx.source_block
        && matches!(
            producer.verb(),
            Some(Verb::Continuous(kir::Lasting {
                hold: kir::Fixed {
                    what: SetExpr::Matching {
                        zone: kir::ZoneExpr::Battlefield,
                        ..
                    },
                    ..
                },
                ..
            }))
        ))
    .then_some(SetExpr::Pool {
        pool: Ref::StepResult {
            step: 0,
            role: kir::StepRole::Objects,
        },
    })
}

/// CR 611.2c, 608.2c: a grant's "they" ("They gain haste until end of
/// turn") names the objects of the step the block account resolved it to:
/// the set a continuous effect captured, or the objects a step recorded.
/// That step is the instruction lowered just before, in the same block, or
/// a member of the sequence lowered just before that earlier readers of it
/// were joined into ("Untap them. They gain haste"). `None` when the
/// account resolved it to anything else.
pub(super) fn recipient_result(
    cx: &mut StepCx<'_>,
    what: &ast::EffectGainAbilitiesWhat,
) -> Result<Option<SetExpr>, Failure> {
    use crate::resolution::vocabulary::{RefEntry, ResolvedRef};

    if let Some(set) = linked_capture(cx, crate::references::recipient(what)) {
        return Ok(Some(set));
    }
    let Some(resolved) = crate::references::recipient(what) else {
        return Ok(None);
    };
    let RefEntry::Ref(entry) = &resolved.entry else {
        return Ok(None);
    };
    if let ResolvedRef::Target(target) = &*entry.r#ref {
        return Ok(acted_targets(cx, target.slot));
    }
    let ResolvedRef::StepResult(result) = &*entry.r#ref else {
        return Ok(None);
    };
    Ok(match recorded_result(cx, result)? {
        Some((_, true)) => return Err(operand("result", "movement_cardinality")),
        Some((pool, false)) => Some(SetExpr::Pool { pool }),
        None => acted_recipient(cx, result)?,
    })
}

/// CR 608.2c: "they" resolved to an announced target names the announced
/// set the block's previous instruction acted on ("put a +1/+1 counter on
/// each of up to two target creatures. They gain trample").
fn acted_targets(cx: &StepCx<'_>, slot: i64) -> Option<SetExpr> {
    let selection = crate::references::selection_of(slot)?;
    let slot = *cx.slots.get(&selection)?;
    let Instruction::Kernel { node, source_block } = cx.program.instructions.last()?;
    if *source_block != cx.source_block {
        return None;
    }
    let set = node.verb()?.acted_set()?;
    let names = match set {
        SetExpr::One {
            object: Ref::Target { slot: at },
        } => *at == slot,
        SetExpr::Targets { slots } => slots.contains(&slot),
        _ => false,
    };
    names.then(|| set.clone())
}

/// CR 608.2c, 611.2c: "they" names the set the previous step acted on,
/// bound once, or the live successors a mass return left; the grant's
/// set is fixed when it begins.
fn acted_recipient(
    cx: &mut StepCx<'_>,
    result: &crate::resolution::vocabulary::ResolvedRefStepResult,
) -> Result<Option<SetExpr>, Failure> {
    use crate::resolution::vocabulary::StepResultRole;
    match result.role {
        StepResultRole::Selection => acted_result(cx, result),
        StepResultRole::Objects => {
            let Some(producer) = result_producer(cx, &result.step, result.role) else {
                return Ok(None);
            };
            let Some(produced) = producer.node.verb().and_then(Produced::of) else {
                return Ok(None);
            };
            let Read::Live(zone) = produced.read else {
                return Ok(None);
            };
            if produced.single {
                return Err(operand("result", "movement_cardinality"));
            }
            // CR 400.7, 608.2f: a move's live successors only for a mass
            // return from a graveyard, a hand or exile (`kir::mass_return`).
            // Any other matching zone is refused by name; a move of
            // announced targets stays unread.
            if let Some(verb @ Verb::Move { what, .. }) = producer.node.verb()
                && !kir::mass_return(verb)
            {
                if matches!(what, SetExpr::Matching { .. }) {
                    return Err(operand("result", "mass_return_zone"));
                }
                return Ok(None);
            }
            let (index, step) = (producer.index, producer.step()?);
            if !claim(cx, index) {
                return Err(operand("result", "multiple_projections"));
            }
            Ok(Some(SetExpr::LiveResult {
                step,
                zone,
                filter: kir::Pred::default(),
            }))
        }
        _ => Ok(None),
    }
}

/// CR 608.2c: "destroy all other creatures" after token creation excludes
/// every object that step recorded (the account's antecedent `result`).
pub(super) fn excluded_result(
    cx: &mut StepCx<'_>,
    result: &crate::resolution::vocabulary::ResolvedRefStepResult,
) -> Result<Ref, Failure> {
    Ok(recorded_result(cx, result)?
        .ok_or_else(|| operand("filter", "other:step_result"))?
        .0)
}

/// The recorded objects of the step `result` names, and whether its
/// producer acts on one object. That step is the instruction lowered just
/// before, in the same block, or a member of the sequence lowered just
/// before; `None` for any other step or a live-successor result.
fn recorded_result(
    cx: &mut StepCx<'_>,
    result: &crate::resolution::vocabulary::ResolvedRefStepResult,
) -> Result<Option<(Ref, bool)>, Failure> {
    use crate::resolution::vocabulary::StepResultRole;

    let Some(producer) = result_producer(cx, &result.step, result.role) else {
        return Ok(None);
    };
    let Some(verb) = producer.node.verb() else {
        return Ok(None);
    };
    let Some(produced) = Produced::of(verb) else {
        return Ok(None);
    };
    let role_matches = match result.role {
        StepResultRole::Objects => true,
        StepResultRole::Selection => produced.selected,
        _ => false,
    };
    if !role_matches || !matches!(produced.read, Read::Recorded) {
        return Ok(None);
    }
    let (index, step) = (producer.index, producer.step()?);
    if !claim(cx, index) {
        return Err(operand("result", "multiple_projections"));
    }
    let pool = Ref::StepResult {
        step,
        role: kir::StepRole::Objects,
    };
    Ok(Some((pool, produced.single)))
}

/// CR 608.2c, 611.2c: "them" after the continuous instruction lowered just
/// before names the set its effect captured; `None` for any other producer.
pub(super) fn continuous_result(
    cx: &mut StepCx<'_>,
    object: &ast::ObjectRef,
) -> Result<Option<SetExpr>, Failure> {
    if !matches!(
        cx.program.instructions.last().and_then(Instruction::verb),
        Some(Verb::Continuous(_))
    ) {
        return Ok(None);
    }
    Ok(step_result(cx, object)?.map(|(set, _)| set))
}

/// CR 400.7j, 608.2h: a measured "it" or singular "that <noun>" the block
/// account resolved to one earlier step's objects reads the one object
/// that step left in a public zone. A pronoun the account resolved to the
/// object a cost acted on reads that object (CR 601.2h, 602.2b; the checker
/// admits it only where the cost records one). A permanent the step put
/// onto the battlefield, or a token it created, is read as it is now, so
/// nothing may move it before the read: no last-known information of it is
/// kept. `None` for any other referent, which is the operand's own
/// lowering. Only a read reaches here: an action on the result keeps the
/// moved-object guard.
pub(super) fn measured_result(
    cx: &mut StepCx<'_>,
    object: &ast::ObjectRef,
) -> Result<Option<Ref>, Failure> {
    use crate::resolution::vocabulary::StepResultRole;

    // CR 608.2h: "the sacrificed creature" names one object an earlier step
    // or cost recorded, like "that"; a plural mention stays refused.
    let related_one = matches!(object, ast::ObjectRef::Related(related)
            if related.number == ast::ObjectRefCopyResultNumber::Singular);
    if !related_one && recorded_mention(object) != Some(false) {
        return Ok(None);
    }
    let Some(result) = account_step_result(object) else {
        return Ok(None);
    };
    if !matches!(
        result.role,
        StepResultRole::Objects | StepResultRole::Selection
    ) {
        return Ok(None);
    }
    if result.step.starts_with("/costs/") {
        return Ok(Some(Ref::CostResult {
            role: kir::StepRole::Objects,
        }));
    }
    // CR 608.2c: "the sacrificed permanent" names its verb, so a step that
    // reads no other and has no such object ("draw two cards") may precede
    // the read. A second sacrifice, or any mill, may not.
    let passes = |node: &kir::Node| {
        related_one
            && kir::step_reads(node).is_some_and(|reads| reads.is_empty())
            && !node.any_verb(&mut |verb| {
                matches!(verb, Verb::Mill { .. }) || kir::object_result(verb).is_some()
            })
    };
    let Some(producer) = producer_past(cx, &result.step, result.role, passes) else {
        return Ok(None);
    };
    let Some(verb) = producer.node.verb() else {
        return Ok(None);
    };
    match kir::object_result(verb) {
        None => return Ok(None),
        Some(kir::ObjectResult::Several) => return Err(operand("result", "movement_cardinality")),
        Some(kir::ObjectResult::Hidden) => return Err(operand("object", "step_result_hidden")),
        Some(kir::ObjectResult::One) => {}
    }
    let stays = matches!(
        verb,
        Verb::CreateTokens { .. }
            | Verb::Move {
                to: kir::Destination::Battlefield { .. }
                    | kir::Destination::BattlefieldWithEffects { .. },
                ..
            }
    );
    let last = producer.index + 1 == cx.program.instructions.len();
    if stays && !(last && producer.later.is_empty()) {
        return Err(operand("object", "step_result_successor"));
    }
    let (index, step) = (producer.index, producer.step()?);
    if !claim(cx, index) {
        return Err(operand("result", "multiple_projections"));
    }
    Ok(Some(Ref::StepResult {
        step,
        role: kir::StepRole::Objects,
    }))
}

/// CR 608.2c: the one card "it" names after an instruction exiled it, as the
/// account resolved it: the step's live successor in exile.
pub(super) fn exiled_card(
    cx: &mut StepCx<'_>,
    object: &ast::ObjectRef,
) -> Result<Option<SetExpr>, Failure> {
    let Some(result) = account_step_result(object) else {
        return Ok(None);
    };
    let Some(producer) = result_producer(cx, &result.step, result.role) else {
        return Ok(None);
    };
    let zone = producer.node.verb().and_then(|verb| match verb {
        Verb::Move { to, .. } => kir::move_result_zone(to),
        Verb::Search { search, .. } => search.result_zone(),
        _ => None,
    });
    if zone != Some(kir::ResultZone::Exile) {
        return Ok(None);
    }
    let (index, step) = (producer.index, producer.step()?);
    if !claim(cx, index) {
        return Err(operand("result", "multiple_projections"));
    }
    Ok(Some(SetExpr::LiveResult {
        step,
        zone: kir::ResultZone::Exile,
        filter: kir::Pred::default(),
    }))
}

/// How a consumer reads a producing step's objects.
#[derive(Clone, Copy)]
enum Read {
    /// The live successors in the move's public destination.
    Live(kir::ResultZone),
    /// The objects the step records, which stay the same objects.
    Recorded,
}

/// A producing step: how its objects are read, whether exactly one object
/// results, the target, source or event object it acted on, and whether its objects are
/// the set it selected.
struct Produced {
    read: Read,
    single: bool,
    object: Option<Ref>,
    selected: bool,
}

impl Produced {
    fn of(verb: &Verb) -> Option<Self> {
        let one = |what: &SetExpr| matches!(what, SetExpr::One { .. });
        let named = |what: &SetExpr| match what {
            SetExpr::One {
                object: object @ (Ref::Target { .. } | Ref::Source | Ref::EventObject { .. }),
            } => Some(*object),
            _ => None,
        };
        let (read, what) = match verb {
            // CR 401.2: one card from the top of one library.
            Verb::ExileLibraryTop {
                player,
                amount,
                until: None,
            } => {
                let single = matches!(player, PlayerExpr::Is { .. })
                    && amount.as_fixed() == Some(&Quantity::from(1));
                return Some(Self {
                    read: Read::Live(kir::ResultZone::Exile),
                    single,
                    object: None,
                    selected: false,
                });
            }
            Verb::Move { what, to } => (Read::Live(kir::move_result_zone(to)?), what),
            // CR 111.1: the tokens the step created, however many a
            // replacement made (CR 614.1).
            Verb::CreateTokens { parts, .. } => {
                return Some(Self {
                    read: Read::Recorded,
                    single: kir::single_token(parts),
                    object: None,
                    selected: false,
                });
            }
            // CR 608.2c, 611.2c: the battlefield permanents a continuous
            // effect captured, which are the ones it selected.
            Verb::Continuous(kir::Lasting {
                hold:
                    kir::Fixed {
                        what:
                            SetExpr::Matching {
                                zone: kir::ZoneExpr::Battlefield,
                                ..
                            },
                        ..
                    },
                ..
            }) => {
                return Some(Self {
                    read: Read::Recorded,
                    single: false,
                    object: None,
                    selected: true,
                });
            }
            _ => return None,
        };
        Some(Self {
            read,
            single: one(what),
            object: named(what),
            selected: false,
        })
    }
}

/// A pronoun for recorded objects: "it" and a singular "that <noun>" name
/// one; "them" and "those <noun>" name several.
pub(crate) fn recorded_mention(object: &ast::ObjectRef) -> Option<bool> {
    match object {
        ast::ObjectRef::It(_) => Some(false),
        ast::ObjectRef::Them(_) => Some(true),
        ast::ObjectRef::That(mention) => Some(mention.plural.is_some()),
        _ => None,
    }
}

/// The account resolved `object` to the objects of the step lowered to
/// instruction `index`, or, when that step's objects are the set it
/// selected, to the selection it acted on.
/// CR 707.12a: "the copy" / "the copies" read the objects of the copy-card
/// step the block account resolved the mention to. That step is the
/// instruction lowered just before, in this block, or a member of the
/// sequence lowered just before that it was joined into ("Exile target
/// card. Copy that card three times. You may cast the copies").
pub(super) fn copy_result(cx: &mut StepCx<'_>, object: &ast::ObjectRef) -> Option<SetExpr> {
    use crate::resolution::vocabulary::StepResultRole;

    let result = account_step_result(object)?;
    if result.role != StepResultRole::Objects {
        return None;
    }
    let producer = result_producer(cx, &result.step, result.role)?;
    if !matches!(producer.node.verb(), Some(Verb::CopyCard { .. })) {
        return None;
    }
    let (index, step) = (producer.index, producer.step().ok()?);
    claim(cx, index).then_some(SetExpr::Pool {
        pool: Ref::StepResult {
            step,
            role: kir::StepRole::Objects,
        },
    })
}

fn names_result(cx: &StepCx<'_>, object: &ast::ObjectRef, index: usize, selected: bool) -> bool {
    use crate::resolution::vocabulary::StepResultRole;

    account_step_result(object).is_some_and(|result| {
        (result.role == StepResultRole::Objects
            || (selected && result.role == StepResultRole::Selection))
            && producer_past(cx, &result.step, result.role, |node| {
                rest_of_pick(cx, index, node)
            })
            .is_some_and(|producer| producer.index == index && producer.member.is_none())
    })
}

/// The action whose result a printed "this way" names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ResultFamily {
    Draw,
    Discard,
    Mill,
    /// CR 406.2: a move to exile.
    Exile,
    /// CR 400.3: a move to a hand or onto the battlefield.
    Return,
    /// CR 701.8a: the permanents a destruction moved off the battlefield.
    Destroy,
    /// CR 701.21a.
    Sacrifice,
    /// CR 122.1, 609.3.
    RemoveCounters,
}

impl ResultFamily {
    fn produces(self, verb: &Verb) -> bool {
        match (self, verb) {
            (Self::Draw, Verb::Draw { .. }) => true,
            (Self::Discard, Verb::Discard { .. }) | (Self::Mill, Verb::Mill { .. }) => true,
            (
                Self::Exile,
                // CR 406.3a: cards exiled face down have nothing to read.
                Verb::Move {
                    to:
                        Destination::Exile {
                            face_down: false, ..
                        },
                    ..
                },
            ) => verb.is_evaluated(),
            (Self::Exile, Verb::ExileLibraryTop { .. })
            | (Self::Destroy, Verb::Destroy { .. })
            | (Self::Sacrifice, Verb::Sacrifice { .. })
            | (Self::RemoveCounters, Verb::RemoveCounters { .. }) => true,
            (
                Self::Return,
                Verb::Move {
                    to: Destination::OwnerHand | Destination::Battlefield { .. },
                    ..
                },
            ) => verb.is_evaluated(),
            _ => false,
        }
    }
}

/// The action a printed "this way" names, and the filter without it. A
/// different relation is handled by its own operand lowerer.
fn this_way(
    filter: &ast::ObjectFilter,
) -> Result<Option<(ResultFamily, ast::ObjectFilter)>, Failure> {
    use ast::ObjectRelationEventResultEvent as Event;
    let Some(ast::ObjectRelation::EventResult(relation)) = filter.relation.as_deref() else {
        return Ok(None);
    };
    let family = match relation.event {
        Event::Discard => ResultFamily::Discard,
        Event::Mill => ResultFamily::Mill,
        // Another exile or return relation ("the exiled card", "cards
        // exiled with") belongs to its own lowerer.
        Event::Exile | Event::Return
            if relation.scope != ast::ObjectRelationEventResultScope::ThisWay =>
        {
            return Ok(None);
        }
        Event::Exile => ResultFamily::Exile,
        Event::Return => ResultFamily::Return,
        Event::Destroy => ResultFamily::Destroy,
        Event::Sacrifice => ResultFamily::Sacrifice,
        _ => return Ok(None),
    };
    if relation.scope != ast::ObjectRelationEventResultScope::ThisWay
        || relation.who.is_some()
        || relation.period.is_some()
    {
        return Err(operand("result", "qualified_event_result"));
    }
    let mut filter = filter.clone();
    filter.relation = None;
    Ok(Some((family, filter)))
}

/// Read the printed relation, leaving the same card predicate shared by
/// library and other public result reads.
pub(crate) fn card_result(
    filter: &ast::ObjectFilter,
    context: Context,
) -> Result<Option<(ResultFamily, Pred)>, Failure> {
    let Some((family, filter)) = this_way(filter)? else {
        return Ok(None);
    };
    // CR 608.2h: a permanent that left the battlefield is read as it last
    // existed there, so its filter is a permanent's.
    let filter = match family {
        ResultFamily::Destroy | ResultFamily::Sacrifice => {
            crate::operands::lower_permanent_filter(&filter, &PlayerExpr::you(context))?
        }
        _ => crate::operands::lower_card_filter(&filter)?,
    };
    Ok(Some((family, filter)))
}

/// Select one direct producer in the same written sequence. Where any
/// competing action appears in a nested node, refuse to guess which result
/// the phrase links to.
pub(crate) fn producer<'a>(
    nodes: impl IntoIterator<Item = &'a kir::Node>,
    family: ResultFamily,
) -> Result<usize, Failure> {
    let is_family = |verb: &Verb| family.produces(verb);
    let mut producer = None;
    for (index, node) in nodes.into_iter().enumerate() {
        let mut count = 0;
        kir::visit_verbs(node, &mut |verb| count += usize::from(is_family(verb)));
        // CR 608.2d: declining a direct destruction leaves no result.
        let action = match (family, node) {
            (ResultFamily::Destroy, kir::Node::Optional { node, .. }) => node.as_ref(),
            _ => node,
        };
        if count > 0
            && (count != 1
                || !action.verb().is_some_and(is_family)
                || producer.replace(index).is_some())
        {
            return Err(operand("result", "ambiguous_event_result"));
        }
    }
    producer.ok_or_else(|| operand("result", "unbound_event_result"))
}

/// CR 109.4, 608.2h: how many permanents an earlier step destroyed or
/// exiled were last controlled by `player`. Each is read as it last existed
/// on the battlefield, so its filter is a permanent's.
/// CR 701.8, 614.6: a destroyed permanent need not have reached a
/// graveyard. Only an explicit arrival clause tests the final destination.
pub(super) fn last_controlled_count(
    cx: &mut StepCx<'_>,
    filter: &ast::ObjectFilter,
    player: PlayerExpr,
) -> Result<Amount, Failure> {
    use ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner::Any;
    let (family, subject, destination) = match filter.relation.as_deref() {
        Some(ast::ObjectRelation::ZoneChange(change))
            if change.scope.is_some()
                && change.period.is_none()
                && change.who.is_none()
                && change.from.is_none()
                && change.to.zone == ast::Zone::Graveyard
                && matches!(change.to.owner.as_deref(), Some(Any))
                && change.to.depth.is_none()
                && change.to.position.is_none() =>
        {
            let mut subject = filter.clone();
            subject.relation = None;
            (
                ResultFamily::Destroy,
                subject,
                Some(kir::ZoneExpr::Graveyards),
            )
        }
        _ => match this_way(filter)? {
            Some((family @ (ResultFamily::Destroy | ResultFamily::Exile), subject)) => {
                (family, subject, None)
            }
            _ => return Err(operand("result", "last_controller")),
        },
    };
    let mut filter =
        crate::operands::lower_permanent_filter(&subject, &PlayerExpr::you(cx.context))?;
    filter.0.push(Atom::ControlledBy { player });
    link(cx, family)?;
    Ok(Amount::Count {
        set: SetExpr::Result {
            step: 0,
            filter,
            destination,
        },
    })
}

pub(super) fn linked_count(
    cx: &mut StepCx<'_>,
    filter: &ast::ObjectFilter,
) -> Result<Option<Amount>, Failure> {
    use ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner as Owner;
    use ast::{ObjectRelationEventResultEvent as Event, ObjectRelationEventResultScope::ThisWay};

    if let Some(ast::ObjectRelation::EventResult(relation)) = filter.relation.as_deref()
        && relation.event == Event::Draw
    {
        let mut filter = filter.clone();
        filter.relation = None;
        if relation.scope != ThisWay
            || relation.who.is_some()
            || relation.period.is_some()
            || !crate::operands::lower_card_filter(&filter)?.is_empty()
        {
            return Err(operand("result", "qualified_draw_count"));
        }
        link(cx, ResultFamily::Draw)?;
        return Ok(Some(Amount::Var {
            of: Ref::StepResult {
                step: 0,
                role: kir::StepRole::Amount,
            },
        }));
    }

    if let Some(ast::ObjectRelation::ZoneChange(relation)) = filter.relation.as_deref()
        && relation.scope.is_some()
    {
        let ast::ZoneRef {
            zone: ast::Zone::Graveyard,
            owner: Some(owner),
            depth: None,
            position: None,
        } = &*relation.to
        else {
            return Err(operand("result", "destination"));
        };
        if relation.period.is_some() || relation.who.is_some() || relation.from.is_some() {
            return Err(operand("result", "qualified_zone_change"));
        }
        let index = link(cx, ResultFamily::Mill)?;
        let Some(Verb::Mill { player, .. }) = cx.program.instructions[index].verb() else {
            unreachable!("checked mill producer");
        };
        let owner_matches = match &**owner {
            Owner::Your => player.is_you(),
            // CR 400.3, 701.17a: milled cards go to their owner's graveyard,
            // the milling player's; "their" names that player when an
            // announced target player milled in the step just before.
            Owner::Their | Owner::ThatPlayer => {
                index + 1 == cx.program.instructions.len()
                    && cx
                        .program
                        .targets
                        .get(cx.floor.targets..)
                        .unwrap_or_default()
                        .iter()
                        .any(|target| *player == PlayerExpr::target(target.slot))
            }
            // CR 400.3, 701.17a: "a graveyard" is any milling player's.
            Owner::Any => player.is_group(),
            _ => false,
        };
        if !owner_matches {
            return Err(operand("result", "unbound_destination_owner"));
        }
        let destination = match &**owner {
            Owner::Any => kir::ZoneExpr::Graveyards,
            _ => kir::ZoneExpr::Graveyard { of: player.clone() },
        };
        let mut filter = filter.clone();
        filter.relation = None;
        return Ok(Some(Amount::Count {
            set: SetExpr::Result {
                step: 0,
                filter: crate::operands::lower_card_filter(&filter)?,
                destination: Some(destination),
            },
        }));
    }

    let Some((family, filter)) = card_result(filter, cx.context)? else {
        return Ok(None);
    };
    link(cx, family)?;
    Ok(Some(Amount::Count {
        set: SetExpr::Result {
            step: 0,
            filter,
            destination: None,
        },
    }))
}

/// CR 608.2h, 701.9a: "the greatest number of cards a player discarded this
/// way": each player of the group bound in turn, counting the earlier
/// discard's cards that player controls, their own (CR 108.4a).
pub(super) fn greatest_discarded(
    cx: &mut StepCx<'_>,
    extremum: &ast::AmountPerPlayerExtremum,
) -> Result<Amount, Failure> {
    let ast::PerPlayerCount::EventResult(count) = &*extremum.count else {
        return Err(operand("amount", "per_player_extremum:count"));
    };
    let players = pilot_player(cx, &extremum.among)?;
    if !players.is_group() {
        return Err(operand("amount", "per_player_extremum:among"));
    }
    let mut of = (*count.of).clone();
    if of.relation.is_some() {
        return Err(operand("amount", "per_player_extremum:relation"));
    }
    of.relation = Some(Box::new(ast::ObjectRelation::EventResult(Box::new(
        ast::ObjectRelationEventResult {
            period: None,
            who: None,
            event: ast::ObjectRelationEventResultEvent::Discard,
            scope: ast::ObjectRelationEventResultScope::ThisWay,
        },
    ))));
    let Some(Amount::Count {
        set:
            SetExpr::Result {
                step,
                mut filter,
                destination,
            },
    }) = linked_count(cx, &of)?
    else {
        return Err(operand("amount", "per_player_extremum:result"));
    };
    let member = cx.vars.bind();
    filter.0.push(kir::Atom::ControlledBy {
        player: PlayerExpr::Is {
            who: Ref::BoundVar { id: member.id() },
        },
    });
    Ok(Amount::Greatest {
        var: member.id(),
        over: kir::Domain::Players { players },
        of: Box::new(Amount::Count {
            set: SetExpr::Result {
                step,
                filter,
                destination,
            },
        }),
    })
}

/// CR 603.2, 608.2c: lower the account's quantity producer. A local
/// discard or sacrifice yields its actual count in the same sequence
/// (CR 701.9, 701.21).
pub(super) fn counted(cx: &mut StepCx<'_>, amount: &ast::Amount) -> Result<Amount, Failure> {
    use crate::resolution::{RefEntry, ResolvedRef, StepResultRole};

    let unproved = || operand("amount", "quantity_unproved");
    let Some(references::Resolved {
        entry: RefEntry::Ref(row),
    }) = references::amount(amount)
    else {
        return Err(unproved());
    };
    let ResolvedRef::StepResult(producer) = row.r#ref.as_ref() else {
        return Err(unproved());
    };
    if producer.role != StepResultRole::Quantity {
        return Err(unproved());
    }
    // CR 113.10, 603.2c: a granted ability reads its own occurrence.
    // The innermost quote excludes both the granting trigger and outer quotes.
    let quoted = references::in_quoted();
    if quoted || producer.step == "/trigger" {
        if quoted {
            let (grant, _) = row.path.rsplit_once("/ability/").ok_or_else(unproved)?;
            if producer.step.strip_suffix("/ability/trigger") != Some(grant) {
                return Err(unproved());
            }
        }
        return if cx.event.supplies_amount(kir::EventAmountRole::Occurrence) {
            Ok(Amount::Var {
                of: Ref::EventAmount,
            })
        } else {
            Err(operand("amount", "quantity_event_unavailable"))
        };
    }

    if producer
        .step
        .strip_prefix("/costs/")
        .is_some_and(|slot| slot.parse::<usize>().is_ok())
    {
        return Ok(Amount::Var {
            of: Ref::CostResult {
                role: kir::StepRole::Amount,
            },
        });
    }

    let Some(found) = result_producer(cx, &producer.step, producer.role) else {
        return Err(unproved());
    };
    let verb = found.node.verb();
    if !verb.is_some_and(|verb| {
        ResultFamily::Discard.produces(verb) || ResultFamily::Sacrifice.produces(verb)
    }) {
        return Err(unproved());
    }
    if matches!(verb, Some(Verb::Discard { player, .. } | Verb::Sacrifice { player, .. }) if player.is_group())
    {
        return Err(operand("amount", "quantity_per_member"));
    }
    let (from, step) = (found.index, found.step().map_err(|_| unproved())?);
    if !claim(cx, from) {
        return Err(operand("amount", "quantity_ambiguous"));
    }
    Ok(Amount::Var {
        of: Ref::StepResult {
            step,
            role: kir::StepRole::Amount,
        },
    })
}

/// CR 608.2e: a step reading a group discard's per-player actual and
/// its producer belong to one player binder.
pub(super) fn member_quantity_sequence(
    sentence: &ast::Sentence,
) -> Option<(std::ops::RangeInclusive<usize>, Vec<&ast::PlayerRef>)> {
    use crate::resolution::{RefEntry, ResolvedRef, StepResultRole};

    let steps = &sentence.steps;
    let mut sequence = None;
    for (from, action) in steps.iter().enumerate() {
        let ast::Effect::Discard(discard) = action else {
            continue;
        };
        if !matches!(
            discard.who.as_ref(),
            ast::PlayerRef::EachPlayer(_) | ast::PlayerRef::EachOpponent(_)
        ) {
            continue;
        }
        let path = references::step_path(action)?;
        let mut readers = steps
            .iter()
            .enumerate()
            .skip(from + 1)
            .filter_map(|(at, action)| {
                let mut reads = false;
                action.visit_operands(|_, node| {
                    if let ast::AbilityNode::Amount(amount) = node
                        && let Some(references::Resolved {
                            entry: RefEntry::Ref(row),
                        }) = references::amount(amount)
                        && let ResolvedRef::StepResult(producer) = row.r#ref.as_ref()
                        && producer.role == StepResultRole::Quantity
                        && producer.step == path
                    {
                        reads = true;
                    }
                });
                reads.then_some(at)
            });
        let Some(last) = readers.next_back() else {
            continue;
        };
        if sequence.is_some() {
            return None;
        }
        let mut subjects = Vec::with_capacity(last - from + 1);
        subjects.push(discard.who.as_ref());
        for action in &steps[from + 1..=last] {
            let who = match action {
                ast::Effect::CreateToken(step) => step.who.as_deref()?,
                ast::Effect::Draw(step) => &step.who,
                _ => return None,
            };
            if who != discard.who.as_ref() {
                return None;
            }
            subjects.push(who);
        }
        sequence = Some((from..=last, subjects));
    }
    sequence
}

/// CR 701.17c: link the block's one mill as this step's result. Only
/// the chooser's own mill is read: the pick moves cards to the chooser's
/// hand, and another player's milled cards are not that player's to take.
pub(super) fn milled(cx: &mut StepCx<'_>) -> Result<(), Failure> {
    let index = link(cx, ResultFamily::Mill)?;
    match cx.program.instructions[index].verb() {
        Some(Verb::Mill { player, .. }) if player.is_you() => Ok(()),
        _ => Err(step("move-zone", "milled_player")),
    }
}

/// CR 608.2c, 608.2h: "for each [kind] counter removed this way" is the
/// number the block's one removal took off its one permanent.
pub(super) fn counters_removed(
    cx: &mut StepCx<'_>,
    removed: &ast::AmountVariantCounterRemoval,
) -> Result<Amount, Failure> {
    let ast::ObjectFilterCounterConstraintsItemCounter::CounterSpec(counter) =
        removed.counter.as_ref()
    else {
        return Err(operand("result", "removed_counter_kind"));
    };
    let kind = crate::operands::object_counter_kind(&counter.r#type)?;
    let index = link(cx, ResultFamily::RemoveCounters)?;
    match cx.program.instructions[index].verb() {
        Some(Verb::RemoveCounters {
            from: SetExpr::One { .. },
            counter: Some(taken),
            ..
        }) if *taken == kind && removed.scope == ast::AmountVariantLifeChangeScope::ThisWay => {
            Ok(Amount::Var {
                of: Ref::StepResult {
                    step: 0,
                    role: kir::StepRole::Amount,
                },
            })
        }
        _ => Err(operand("result", "removed_counters")),
    }
}

fn link(cx: &mut StepCx<'_>, family: ResultFamily) -> Result<usize, Failure> {
    // CR 700.2: a chosen mode reads only its own instructions, never an
    // earlier chosen mode's in the shared program.
    let instructions = &cx.program.instructions;
    let base = instructions
        .iter()
        .rposition(|instruction| instruction.source_block() != cx.source_block)
        .map_or(0, |index| index + 1)
        .max(cx.floor.instructions);
    let index = base
        + producer(
            instructions[base..]
                .iter()
                .map(|Instruction::Kernel { node, .. }| node),
            family,
        )?;
    if cx.result_from.is_some_and(|previous| previous != index) {
        return Err(operand("result", "multiple_projections"));
    }
    cx.result_from = Some(index);
    Ok(index)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum PlayerResultRead {
    Drew,
    Unable,
    /// CR 608.2c, 608.2d: the members of a group "may" who said yes.
    Performed,
}

pub(crate) fn player_result_read(filtered: &ast::PlayerRefFiltered) -> Option<PlayerResultRead> {
    if filtered.random.is_some() {
        return None;
    }
    let filter = &filtered.filter;
    let preceding = (crate::operands::player_filter_fields(filter) == ["precedingAction"])
        .then_some(filter.preceding_action)
        .flatten();
    if preceding == Some(ast::PlayerFilterPrecedingAction::Unable) {
        Some(PlayerResultRead::Unable)
    } else if preceding == Some(ast::PlayerFilterPrecedingAction::Performed) {
        Some(PlayerResultRead::Performed)
    } else if reads_draw_players(filter) {
        Some(PlayerResultRead::Drew)
    } else {
        None
    }
}

/// CR 121.2, 608.2c: this filter reads only the successful drawers.
fn reads_draw_players(filter: &ast::PlayerFilter) -> bool {
    let ast::PlayerFilter {
        all_of: None,
        damage_history: None,
        hand_size: None,
        life_total: None,
        counter_constraints: None,
        controls: None,
        life_change: None,
        chose_option: None,
        cast_history: None,
        attack_history: None,
        other_than: None,
        other: None,
        attacking_player: None,
        preceding_action: None,
        event_results: Some(result),
        friend_or_foe: None,
        searched: None,
        voted_for: None,
        zone_change_history: None,
    } = filter
    else {
        return false;
    };
    let ast::PlayerFilterEventResults { of, comparison } = result.as_ref();
    of.cls == Some(ast::ObjectFilterCls::Card)
        && crate::operands::present_fields(of) == ["cls", "relation"]
        && matches!(of.relation.as_deref(), Some(ast::ObjectRelation::EventResult(event))
        if matches!(event.as_ref(), ast::ObjectRelationEventResult {
            period: None,
            who: None,
            event: ast::ObjectRelationEventResultEvent::Draw,
            scope: ast::ObjectRelationEventResultScope::ThisWay,
        }))
        && matches!(comparison.as_ref(), ast::Comparison { op: ast::ComparisonOp::Ge, value }
            if matches!(value.as_ref(), ast::Amount::Fixed(amount) if amount.value == 1))
}

/// CR 608.2c: the account supplies the producer, and only a checked
/// instruction in the same sequence can supply its player projection.
pub(super) fn reported_players(
    cx: &mut StepCx<'_>,
    who: &ast::PlayerRef,
    filtered: &ast::PlayerRefFiltered,
    read: PlayerResultRead,
) -> Result<PlayerExpr, Failure> {
    use crate::resolution::{RefEntry, ResolvedRef, StepResultRole};

    let unproved = || operand("player_result", "unproved");
    let Some(references::Resolved {
        entry: RefEntry::Ref(row),
    }) = references::player(who)
    else {
        return Err(unproved());
    };
    let ResolvedRef::StepResult(producer) = row.r#ref.as_ref() else {
        return Err(unproved());
    };
    if producer.role != StepResultRole::Player {
        return Err(unproved());
    }
    let base = match filtered.base.as_ref() {
        ast::PlayerRef::EachPlayer(_) => PlayerExpr::EachPlayer,
        ast::PlayerRef::EachOpponent(_) => PlayerExpr::opponents(cx.context),
        _ => return Err(unproved()),
    };
    let instructions = &cx.program.instructions;
    let (from, member) = references::instruction_of(&producer.step)
        .map(|from| (from, None))
        .or_else(|| {
            references::member_enclosing(&producer.step).map(|(from, member)| (from, Some(member)))
        })
        .ok_or_else(unproved)?;
    let Some(Instruction::Kernel { node, source_block }) = instructions.get(from) else {
        return Err(unproved());
    };
    let action = match (member, node) {
        (None, _) => node,
        (Some(member), kir::Node::Seq(nodes)) => nodes.get(member).ok_or_else(unproved)?,
        _ => return Err(unproved()),
    };
    let compatible = match (read, action.verb()) {
        (PlayerResultRead::Drew, Some(Verb::Draw { player, .. })) => player == &base,
        (PlayerResultRead::Unable, Some(verb)) => kir::group_movement_player(verb) == Some(&base),
        // The account proved the producer is the group's "may", which the
        // block's control wraps after it lowers (`compose::control`); the
        // kernel checker proves the wrapped step projects its players.
        (PlayerResultRead::Performed, Some(_)) => true,
        _ => false,
    };
    if from < cx.floor.instructions
        || from + 1 != instructions.len()
        || *source_block != cx.source_block
        || !compatible
        || cx.result_from.is_some_and(|previous| previous != from)
    {
        return Err(unproved());
    }
    cx.result_from = Some(from);
    let actual = PlayerExpr::Is {
        who: Ref::StepResult {
            step: u32::try_from(member.unwrap_or(0)).map_err(|_| unproved())?,
            role: kir::StepRole::Player,
        },
    };
    Ok(match read {
        PlayerResultRead::Drew | PlayerResultRead::Performed => actual,
        PlayerResultRead::Unable => {
            let member = cx.vars.bind();
            let var = member.id();
            PlayerExpr::Where {
                players: Box::new(base),
                var,
                condition: Box::new(kir::Cond::Not {
                    condition: Box::new(kir::Cond::Among {
                        player: PlayerExpr::Is {
                            who: Ref::BoundVar { id: var },
                        },
                        players: actual,
                    }),
                }),
            }
        }
    })
}

pub(super) fn join_instructions(program: &mut SpellProgram, from: usize, instruction: Instruction) {
    let Instruction::Kernel { node, source_block } = instruction;
    // CR 608.2c: a reader of a snapshot acts inside its scope
    // ([`acted_selection`]).
    if let [
        Instruction::Kernel {
            node: kir::Node::BindObjects { body, .. },
            ..
        },
    ] = &mut program.instructions[from..]
        && let kir::Node::Seq(nodes) = body.as_mut()
    {
        nodes.push(node);
        return;
    }
    // CR 608.2c: a further reader of a joined member reads it in the same
    // sequence, after the readers before it.
    if crate::references::is_joined(from)
        && let [
            Instruction::Kernel {
                node: kir::Node::Seq(nodes),
                ..
            },
        ] = &mut program.instructions[from..]
    {
        nodes.push(node);
        return;
    }
    let mut nodes: Vec<_> = program
        .instructions
        .drain(from..)
        .map(|Instruction::Kernel { node, .. }| node)
        .collect();
    nodes.push(node);
    program.instructions.push(Instruction::Kernel {
        node: kir::Node::Seq(nodes),
        source_block,
    });
}
