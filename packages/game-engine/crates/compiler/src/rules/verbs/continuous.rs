//! CR 611.2a,c, 613.1b,e-f, 613.4b: resolved battlefield effects.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use kir::{Change, ChangeOp, CopyException, SubtypeFamily, Until};

/// CR 611.2c, 613.1: one resolving continuous effect of `changes` on the
/// objects `what` captures, lasting `until`.
pub(super) fn effect(what: SetExpr, changes: Vec<Change>, until: Until) -> Verb {
    Verb::Continuous {
        what,
        changes,
        until,
    }
}

/// CR 611.2a-b, 514.2: how long a resolving continuous effect lasts. No
/// stated duration is indefinite. Each verb admits its own subset and names
/// its own failure. `recipient` is the lowered set the effect captures,
/// once known (CR 611.2c).
pub(super) fn until(
    cx: &mut StepCx<'_>,
    duration: Option<&ast::Duration>,
    recipient: Option<&SetExpr>,
) -> Option<Until> {
    match duration {
        None | Some(ast::Duration::RestOfGame(_)) => Some(Until::Indefinite),
        Some(ast::Duration::EndOfTurn(_) | ast::Duration::ThisTurn(_)) => Some(Until::EndOfTurn),
        // CR 511.2, 511.3: "this combat" ends with the combat phase.
        Some(ast::Duration::EndOfCombat(_) | ast::Duration::ThisCombat(_)) => {
            Some(Until::EndOfCombat)
        }
        Some(ast::Duration::YourNextTurn(_)) => Some(Until::ControllerNextTurn),
        Some(ast::Duration::EndOfYourNextTurn(_)) => Some(Until::EndOfControllerNextTurn),
        Some(ast::Duration::AsLongAs(d)) => {
            as_long_as(cx, &d.condition, recipient).map(|cond| Until::AsLongAs { cond })
        }
        Some(_) => None,
    }
}

/// CR 611.2b-c: a verb whose "as long as" bound may name the objects it
/// captures reads the bound twice. `Ok(None)` defers an "as long as" that
/// failed without them; any other unread duration fails with `unread`.
pub(super) fn early_until(
    cx: &mut StepCx<'_>,
    duration: Option<&ast::Duration>,
    unread: &dyn Fn() -> Failure,
) -> Result<Option<Until>, Failure> {
    match until(cx, duration, None) {
        Some(until) => Ok(Some(until)),
        None if matches!(duration, Some(ast::Duration::AsLongAs(_))) => Ok(None),
        None => Err(unread()),
    }
}

/// The deferred bound, read with the captured objects. While deferred, any
/// failure of the verb's own operands is still the duration's, as it was
/// when the duration was read first.
pub(super) fn late_until(
    cx: &mut StepCx<'_>,
    duration: Option<&ast::Duration>,
    early: Option<Until>,
    what: Result<SetExpr, Failure>,
    unread: &dyn Fn() -> Failure,
) -> Result<(SetExpr, Until), Failure> {
    match early {
        Some(until) => Ok((what?, until)),
        None => {
            let what = what.map_err(|_| unread())?;
            let until = until(cx, duration, Some(&what)).ok_or_else(unread)?;
            Ok((what, until))
        }
    }
}

/// CR 611.2b: a printed "for as long as" bound, lowered by the one
/// condition lowering ([`crate::compose::condition::lower`]). The checker
/// admits it at [`kir::CondSite::Duration`]. "This permanent remains on the
/// battlefield" is its source incarnation there (CR 400.7). A spell's
/// source is never on the battlefield, so its only bound is one on the
/// objects its choice chose, each read as its own [`Ref::Recipient`].
pub(super) fn as_long_as(
    cx: &mut StepCx<'_>,
    condition: &ast::Condition,
    recipient: Option<&SetExpr>,
) -> Option<kir::Cond> {
    let context = cx.context;
    let chosen = matches!(
        recipient,
        Some(SetExpr::Pool {
            pool: Ref::BoundVar { .. }
        })
    );
    if context == Context::Spell && !chosen {
        return None;
    }
    if let ast::Condition::Remains(remains) = condition {
        return (crate::references::names_source(&remains.what)
            && matches!(
                &*remains.zone,
                ast::ZoneRef {
                    zone: ast::Zone::Battlefield,
                    owner: None,
                    depth: None,
                    position: None,
                }
            ))
        .then(|| kir::Cond::Exists {
            set: SetExpr::battlefield(kir::Pred(vec![Atom::Is {
                object: Ref::Source,
            }])),
        });
    }
    let reject = || step("duration", "as_long_as");
    // CR 611.2c: a printed mention of the captured recipient ("that
    // creature") names it, resolved by the step's own referent reading.
    let recipient = match recipient {
        Some(SetExpr::One {
            object: object @ Ref::Target { .. },
        }) => Some(object),
        _ => None,
    };
    let cx = std::cell::RefCell::new(cx);
    let object = |_: &str, what: &ast::ObjectRef, previous: bool| {
        if chosen && !previous && crate::operands::names_chosen(what) {
            return Ok(Ref::Recipient);
        }
        let named = referent::permanent(&mut cx.borrow_mut(), what).map_err(|_| reject())?;
        (!previous && recipient == Some(&named))
            .then_some(named)
            .ok_or_else(reject)
    };
    let site = crate::compose::condition::Site {
        you: PlayerExpr::you(context),
        resolved: None,
        event_pattern: None,
        set: &|_, _| Err(reject()),
        amount: &|_, _| Err(reject()),
        reject: &|_| reject(),
        object: (chosen || recipient.is_some()).then_some(&object),
        at: crate::compose::condition::ReadAt::Duration,
        leaf: None,
        vars: &crate::compose::vars::VarIds::default(),
    };
    crate::compose::condition::lower(&site, "duration/condition", condition).ok()
}

fn objects(cx: &mut StepCx<'_>, what: &ast::ObjectRef) -> Result<SetExpr, Failure> {
    if is_set(what) {
        return referent::board_set(cx, what);
    }
    if crate::references::names_source(what) && cx.context != Context::Spell {
        return Ok(SetExpr::source());
    }
    if let Some(object) = attached_host(cx, what, TargetRequirement::Permanent)? {
        return Ok(SetExpr::One { object });
    }
    if let Some(set) = referent::pronoun(cx, what)? {
        return Ok(set);
    }
    // A plain creature mention of an already announced occurrence uses
    // that slot's filter, including any printed qualifiers on its declaration.
    if let Ok((filter, selection, _)) = target_occurrence(what)
        && present_fields(filter) == ["types"]
        && matches!(filter.types.as_deref(), Some([kind]) if kind == "creature")
        && let Some(&slot) = cx.slots.get(selection)
    {
        return Ok(SetExpr::target(slot));
    }
    // CR 611.2c, 109.2b, 400.7a: a resolved change can reach a spell; the checker
    // admits which changes may.
    printed_set(cx, what, TargetRequirement::SpellOrPermanent)
}

pub(super) fn control(
    cx: &mut StepCx<'_>,
    who: &ast::PlayerRef,
    what: &ast::ObjectRef,
    duration: Option<&ast::Duration>,
) -> Result<Instruction, Failure> {
    let spelled = duration.map(variant).unwrap_or_default();
    let unread = || step("gain-control", &format!("duration:{spelled}"));
    if matches!(
        duration,
        Some(ast::Duration::ThisTurn(_) | ast::Duration::YourNextTurn(_))
    ) {
        return Err(unread());
    }
    let early = early_until(cx, duration, &unread)?;
    let controller = match gain_controller(cx, who) {
        Ok(controller) => controller,
        Err(_) if early.is_none() => return Err(unread()),
        Err(failure) => return Err(failure),
    };
    let Some(controller) = controller else {
        let until = early.ok_or_else(unread)?;
        return owners_regain(cx, who, what, until);
    };
    let what = objects(cx, what);
    let (what, until) = late_until(cx, duration, early, what, &unread)?;
    Ok(cx.act(effect(
        what,
        vec![Change::Controller { player: controller }],
        until,
    )))
}

/// CR 109.5: the player who gains control; `None` for "each player", whose
/// owners regain theirs.
fn gain_controller(
    cx: &mut StepCx<'_>,
    who: &ast::PlayerRef,
) -> Result<Option<PlayerExpr>, Failure> {
    Ok(Some(match who {
        ast::PlayerRef::You(_) => PlayerExpr::you(cx.context),
        ast::PlayerRef::TargetOpponent(target) => match &**target {
            ast::PlayerRefTargetOpponent {
                count: None,
                up_to: None,
                random: None,
                selection_id: Some(id),
            } => PlayerExpr::target(bind_target(
                cx.program,
                cx.slots,
                id,
                TargetDomain::OpponentPlayer,
            )?),
            _ => return Err(step("gain-control", "qualified_player")),
        },
        ast::PlayerRef::TargetPlayer(_) => {
            lower_player_ref(cx.program, cx.slots, who.clone(), cx.context)?
        }
        ast::PlayerRef::EachPlayer(_) => return Ok(None),
        other => {
            return Err(step(
                "gain-control",
                &format!("controller:{}", variant(other)),
            ));
        }
    }))
}

/// CR 608.2c, 108.3: "each player gains control of all [permanents] they
/// own". "They" is each player in turn and each permanent has one owner,
/// so the instruction is one control change: every matching permanent goes
/// to its own owner. CR 608.2f, 611.2c, 613.7b: the set is captured once,
/// before any of it changes control, and the change gets one timestamp.
/// Any other each-player control change (a set the players don't
/// partition) rejects.
fn owners_regain(
    cx: &mut StepCx<'_>,
    who: &ast::PlayerRef,
    what: &ast::ObjectRef,
    until: Until,
) -> Result<Instruction, Failure> {
    let ast::ObjectRef::All(set) = what else {
        return Err(step("gain-control", "controller:each_player"));
    };
    let Some(owned_by) = set.filter.owned_by.as_deref() else {
        return Err(step("gain-control", "controller:each_player"));
    };
    if until != Until::Indefinite {
        return Err(step("gain-control", "controller:each_player"));
    }
    let path = crate::references::player_path(who)
        .ok_or_else(|| operand("gain-control", "member_unplaced"))?;
    // "They" must name the member: bind it only to read the owner.
    {
        let vars = cx.vars;
        let member = vars.bind_named(&path);
        let member = PlayerExpr::Is {
            who: Ref::BoundVar { id: member.id() },
        };
        if pilot_player(cx, owned_by)? != member || pilot_player(cx, who)? != member {
            return Err(step("gain-control", "owner_partition"));
        }
    }
    let filter = ast::ObjectFilter {
        owned_by: None,
        ..(*set.filter).clone()
    };
    Ok(Instruction::Kernel {
        node: kir::Node::Do(effect(
            SetExpr::battlefield(board_filter(&filter, cx.context, cx.x.is_none())?),
            vec![Change::Controller {
                player: PlayerExpr::OwnerOf {
                    object: Ref::Recipient,
                },
            }],
            until,
        )),
        source_block: cx.source_block,
    })
}

pub(super) fn lower_become(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
    spec: &ast::BecomeSpec,
    duration: Option<&ast::Duration>,
) -> Result<Instruction, Failure> {
    // CR 707.2, 611.2c: "becomes a copy of [permanent]", with no other
    // change, for its printed duration. Its exceptions are the ability that
    // made it (CR 707.9a) and the characteristics an entry copy changes
    // (CR 707.9b); others reject.
    if let ast::BecomeSpec {
        copy_of: Some(original),
        copy_exceptions,
        types: None,
        subtypes: None,
        colors: None,
        power: None,
        toughness: None,
        in_addition: None,
    } = spec
    {
        let mut exceptions = Vec::new();
        for change in copy_exceptions.iter().flatten() {
            match change {
                ast::CopyCharacteristicChange::Abilities(change)
                    if matches!(
                        change.abilities.as_slice(),
                        [ast::GainedAbility::ThisAbility(_)]
                    ) =>
                {
                    exceptions.push(CopyException::ThisAbility {});
                }
                change => {
                    exceptions.extend(crate::rules::statics::copy_change(change, None, &|code| {
                        step("become", &format!("copy_exception:{code}"))
                    })?)
                }
            }
        }
        // CR 115.3: "becomes a copy of another target" names the target
        // printed before it.
        if let (ast::ObjectRef::Target(_), ast::ObjectRef::Target(copied)) =
            (what, original.as_ref())
            && copied.filter.other.is_some()
        {
            printed_target(cx, what, TargetRequirement::Permanent)?;
        }
        let of = super::tokens::copied_permanent(cx, original, "become", false)?;
        return setter(cx, what, vec![Change::Copy { of, exceptions }], duration);
    }
    let ast::BecomeSpec {
        copy_of: None,
        copy_exceptions: None,
        types,
        subtypes,
        colors,
        power,
        toughness,
        in_addition,
    } = spec
    else {
        return Err(step("become", "characteristic_shape"));
    };
    let artifact = types.as_deref().is_some_and(|types| {
        types.len() == 2
            && types.iter().any(|t| t == "artifact")
            && types.iter().any(|t| t == "creature")
    });
    let creature_subtypes = |op| Change::Subtypes {
        op,
        family: SubtypeFamily::Creature,
        subtypes: subtypes.clone().unwrap_or_default(),
    };
    let mut changes = match (types.as_deref(), in_addition) {
        (None, None) if subtypes.is_none() => vec![],
        // CR 205.1a: "becomes a [creature type]" replaces its creature types.
        (None, None)
            if subtypes
                .as_deref()
                .is_some_and(|s| s.iter().all(|t| kir::is_creature_subtype(t))) =>
        {
            vec![creature_subtypes(ChangeOp::Set)]
        }
        // CR 205.1b: "artifact creature" retains existing card types; a
        // "[creature type] artifact creature" replaces its creature types.
        (_, None) if artifact => {
            let mut changes = vec![Change::AddTypes {
                kinds: vec![CardKind::Artifact, CardKind::Creature],
            }];
            if subtypes.is_some() {
                changes.push(creature_subtypes(ChangeOp::Set));
            }
            changes
        }
        (Some([kind]), Some(ast::BecomeSpecInAddition::Types)) if kind == "creature" => {
            let mut changes = vec![Change::AddTypes {
                kinds: vec![CardKind::Creature],
            }];
            if subtypes.as_deref().is_some_and(|s| !s.is_empty()) {
                changes.push(creature_subtypes(ChangeOp::Add));
            }
            changes
        }
        (Some([kind]), Some(ast::BecomeSpecInAddition::Types))
            if kind == "artifact" && subtypes.is_none() =>
        {
            vec![Change::AddTypes {
                kinds: vec![CardKind::Artifact],
            }]
        }
        // CR 205.1b, 205.3d: "becomes a [creature type] in addition to its
        // other types" keeps every card type and subtype it has.
        (None, Some(ast::BecomeSpecInAddition::Types))
            if subtypes.as_deref().is_some_and(|s| {
                !s.is_empty() && s.iter().all(|t| kir::is_creature_subtype(t))
            }) =>
        {
            vec![creature_subtypes(ChangeOp::Add)]
        }
        _ => return Err(step("become", "type_operation")),
    };
    if let Some(colors) = colors {
        changes.push(Change::Colors {
            op: ChangeOp::Set,
            colors: kir::ColorsValue::Listed {
                colors: colors.iter().map(color).collect(),
            },
        });
    }
    push_base(
        &mut changes,
        power.as_deref().map(fixed_stat).transpose()?,
        toughness.as_deref().map(fixed_stat).transpose()?,
    );
    setter(cx, what, changes, duration)
}

/// CR 613.4b: a fixed base power, toughness or both.
fn push_base(changes: &mut Vec<Change>, power: Option<Quantity>, toughness: Option<Quantity>) {
    if power.is_some() || toughness.is_some() {
        changes.push(Change::SetPowerToughness {
            power: power.map(Amount::fixed),
            toughness: toughness.map(Amount::fixed),
        });
    }
}

fn fixed_stat(amount: &ast::Amount) -> Result<Quantity, Failure> {
    match amount {
        ast::Amount::Fixed(n) => Ok(n.value.into()),
        other => Err(operand("base_stat", variant(other))),
    }
}

pub(super) fn modify(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
    modifiers: &[ast::ResolvingCharacteristicModifier],
    stated_as: Option<ast::EffectModifyCharacteristicsStatedAs>,
    duration: Option<&ast::Duration>,
) -> Result<Instruction, Failure> {
    // CR 608.2d: a color chosen as the effect is applied is bound by a
    // decided choice around the effect, held while it is lowered.
    let vars = cx.vars;
    let mut chosen = None;
    // Each modifier kind is stated once; the changes keep layer order.
    let (mut types, mut colors, mut base, mut keywords) = (None, None, None, None);
    let mut quoted = vec![];
    for modifier in modifiers {
        use ast::ResolvingCharacteristicModifier as M;
        match modifier {
            M::Types(m) if types.is_none() => {
                let mut change = (*m.change).clone();
                let mut changes = vec![];
                use ast::TypeChangeCardTypesOperation as Op;
                if change.card_types.is_none() && all_creature_types(&change, Op::Remove) {
                    // CR 205.3m, 613.1d: replace the whole family after changeling.
                    types = Some(vec![Change::Subtypes {
                        op: ChangeOp::Set,
                        family: SubtypeFamily::Creature,
                        subtypes: vec![],
                    }]);
                    continue;
                }
                let all = all_creature_types(&change, Op::Add);
                if all {
                    change.subtypes = None;
                }
                if change.card_types.is_some() || !all {
                    changes.extend(type_changes::Site::Resolving.lower(&change)?);
                }
                if all {
                    changes.push(Change::AllCreatureTypes);
                }
                types = Some(changes);
            }
            M::Colors(m) if colors.is_none() => {
                let ast::ResolvingCharacteristicModifierColors {
                    operation,
                    colors: listed,
                } = &**m;
                use ast::ResolvingCharacteristicModifierColorsColors as Colors;
                use ast::ResolvingCharacteristicModifierColorsColorsFreshChoiceQuantity as Quantity;
                let value = match &**listed {
                    Colors::Array(listed) => kir::ColorsValue::Listed {
                        colors: listed.iter().map(color).collect(),
                    },
                    // CR 105.4, 608.2d: "the color of your choice" names
                    // one color and "the color or colors of your choice"
                    // one to five, as the effect is applied; one choice
                    // serves every recipient.
                    Colors::FreshChoice(choice)
                        if matches!(*choice.who, ast::PlayerRef::You(_)) =>
                    {
                        let bound = vars.bind();
                        let var = bound.id();
                        let maximum = match choice.quantity {
                            Quantity::One => 1,
                            Quantity::OneOrMore => 5,
                        };
                        chosen = Some((bound, 1, maximum));
                        kir::ColorsValue::Chosen { var }
                    }
                    _ => return Err(step("modify-characteristics", "color_choice")),
                };
                colors = Some(Change::Colors {
                    op: change_op(*operation),
                    colors: value,
                });
            }
            M::Variant(m) if base.is_none() => {
                let ast::ResolvingCharacteristicModifierVariant::Modifier(m) = &**m;
                let ast::ResolvingCharacteristicModifierVariantModifier {
                    modifier: Some(ast::LitBasePt::BasePt),
                    value_scope,
                    power,
                    toughness,
                } = &**m
                else {
                    return Err(step("modify-characteristics", "base_stat_shape"));
                };
                base = match (power.as_deref(), toughness.as_deref()) {
                    (None, None) => {
                        return Err(step("modify-characteristics", "missing_base_stats"));
                    }
                    // CR 611.2d, 608.2h: "an X/X" sets both stats to one
                    // sentence binding read once, the same for each object.
                    (Some(power @ ast::Amount::X(_)), Some(ast::Amount::X(_))) => {
                        let shared = pilot_amount(cx, power)?;
                        Some(Change::SetPowerToughness {
                            power: Some(shared.clone()),
                            toughness: Some(shared),
                        })
                    }
                    _ if value_scope.is_some() => {
                        return Err(step("modify-characteristics", "base_stat_scope"));
                    }
                    (power, toughness) => {
                        let mut stats = vec![];
                        push_base(
                            &mut stats,
                            power.map(fixed_stat).transpose()?,
                            toughness.map(fixed_stat).transpose()?,
                        );
                        stats.pop()
                    }
                };
            }
            M::Abilities(m)
                if keywords.is_none() && quoted.is_empty() && !m.abilities.is_empty() =>
            {
                let mut granted = vec![];
                for ability in &m.abilities {
                    match ability {
                        ast::GainedAbility::Quoted(grant) => quoted.push(
                            gain_abilities::quoted_grant(&grant.ability, "modify-characteristics")?,
                        ),
                        _ => granted.push(gain_abilities::keyword(ability)?),
                    }
                }
                keywords =
                    (!granted.is_empty()).then_some(Change::AddKeywords { keywords: granted });
            }
            other => return Err(step("modify-characteristics", &variant(other))),
        }
    }
    let mut changes = types.unwrap_or_default();
    changes.extend(colors);
    changes.extend(keywords);
    changes.extend(quoted);
    changes.extend(base);
    let instruction = setter(cx, what, changes, duration)?;
    let Instruction::Kernel { node, .. } = &instruction;
    if stated_as.is_some()
        && crate::references::objects_step(what).is_some()
        && (!kir::reads_past(node) || chosen.is_some() || duration.is_some())
    {
        return Err(step("modify-characteristics", "entry_timing"));
    }
    let Some((bound, minimum, maximum)) = chosen else {
        return Ok(instruction);
    };
    let Instruction::Kernel { node, source_block } = instruction;
    Ok(Instruction::Kernel {
        node: kir::Node::Choose {
            var: bound.id(),
            chooser: kir::ChoiceBy::decision(PlayerExpr::you(cx.context)),
            domain: kir::ChoiceDomain::Value {
                kind: kir::ValueDomain::Colors { minimum, maximum },
            },
            body: Box::new(node),
        },
        source_block,
    })
}

/// CR 611.2e: the block account bound the statement to this Move's
/// successor. Keep its instruction address and produce no later setter.
pub(super) fn on_entry(
    program: &mut SpellProgram,
    instruction: Instruction,
    context: Context,
) -> Result<(), Failure> {
    let gap = || step("modify-characteristics", "entry_result");
    let Instruction::Kernel {
        node:
            kir::Node::Do(Verb::Continuous {
                what:
                    SetExpr::Past {
                        of: kir::Past::Kept { id },
                        reached: Some(kir::ZoneExpr::Battlefield),
                        ..
                    },
                changes,
                until: Until::Indefinite,
            }),
        source_block,
    } = instruction
    else {
        return Err(gap());
    };
    let Some(Instruction::Kernel {
        node: moved,
        source_block: block,
    }) = (program.instructions.last_mut())
        .filter(|Instruction::Kernel { node, .. }| node.kept() == Some(id))
    else {
        return Err(gap());
    };
    // This one reader becomes part of the Move, so its name goes.
    if let kir::Node::Keep { node, .. } = moved {
        *moved = std::mem::replace(&mut **node, kir::Node::Seq(Vec::new()));
    }
    let kir::Node::Do(Verb::Move {
        what: SetExpr::One {
            object: Ref::Target { slot },
        },
        to,
    }) = moved
    else {
        return Err(gap());
    };
    if *block != source_block
        || !program
            .targets
            .get(*slot as usize)
            .is_some_and(TargetSpec::graveyard_creature)
        || !matches!(to, kir::Destination::Battlefield { controller, tapped: false, counters, attacking: None, face_down: None }
            if *controller == PlayerExpr::you(context) && counters.is_empty())
    {
        return Err(gap());
    }
    if changes.iter().any(|change| matches!(change, Change::AddKeywords { keywords } if keywords.contains(&KeywordAbility::Haste))) {
        return Err(step("modify-characteristics", "entry_haste"));
    }
    *to = kir::Destination::BattlefieldWithEffects { changes };
    Ok(())
}

fn all_creature_types(change: &ast::TypeChange, op: ast::TypeChangeCardTypesOperation) -> bool {
    matches!(
        change,
        ast::TypeChange { subtypes: Some(subtypes), chosen_subtype: None, supertypes: None, .. }
            if matches!(subtypes.as_slice(), [ast::TypeChangeSubtypesItem {
                family: ast::SubtypeFamily::Creature,
                operation,
                types,
            }] if *operation == op && matches!(&**types, ast::TypeChangeSubtypesItemTypes::All(all) if all.basic.is_none()))
    )
}

pub(super) fn all_types_with_setter(
    setter: &ast::EffectSetPt,
    what: &ast::ObjectRef,
    modifiers: &[ast::ResolvingCharacteristicModifier],
    duration: &ast::Duration,
) -> bool {
    *setter.what == *what
        && setter.duration.as_deref() == Some(duration)
        && matches!(modifiers, [ast::ResolvingCharacteristicModifier::Types(types)]
            if types.change.card_types.is_none() && all_creature_types(&types.change, ast::TypeChangeCardTypesOperation::Add))
}

// CR 611.2c-d, 613.4b: read one fixed or shared resolution value and keep
// the recipient set from this instant. A co-stated subtype grant is one effect.
pub(super) fn set_pt(
    cx: &mut StepCx<'_>,
    action: &ast::EffectSetPt,
    all_types: bool,
) -> Result<Instruction, Failure> {
    let ast::EffectSetPt {
        optional: None,
        decided_by: None,
        starting_with: None,
        for_each: None,
        for_each_beyond: None,
        for_each_vote: None,
        what,
        power,
        toughness,
        duration: Some(duration),
    } = action
    else {
        return Err(step("set-pt", "qualified_base_stats"));
    };
    // CR 611.2d: one value read once sets both stats.
    let stat = match (&**power, &**toughness) {
        (ast::Amount::X(_), ast::Amount::X(_)) => {
            let shared = pilot_amount(cx, power)?;
            (shared.clone(), shared)
        }
        (ast::Amount::Fixed(_), ast::Amount::Fixed(_)) => (
            Amount::fixed(fixed_stat(power)?),
            Amount::fixed(fixed_stat(toughness)?),
        ),
        _ => return Err(step("set-pt", "base_stat_amount")),
    };
    let mut changes = vec![];
    if all_types {
        changes.push(Change::AllCreatureTypes);
    }
    changes.push(Change::SetPowerToughness {
        power: Some(stat.0),
        toughness: Some(stat.1),
    });
    setter(cx, what, changes, Some(duration))
}

/// CR 611.2a-c: a setter for its printed duration; none is indefinite. The
/// checker's [`kir::ContinuousKind`] table decides which it admits.
fn setter(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
    changes: Vec<Change>,
    duration: Option<&ast::Duration>,
) -> Result<Instruction, Failure> {
    let unread = || {
        operand(
            "characteristic_duration",
            duration.map_or_else(String::new, variant),
        )
    };
    let early = early_until(cx, duration, &unread)?;
    let what = objects(cx, what);
    let (what, until) = late_until(cx, duration, early, what, &unread)?;
    Ok(cx.act(effect(what, changes, until)))
}

/// CR 113.10, 613.1f: remove all abilities or just the listed keywords.
pub(super) fn lose_abilities(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
    removal: &ast::AbilityRemoval,
    duration: Option<&ast::Duration>,
) -> Result<Instruction, Failure> {
    let change = match removal {
        ast::AbilityRemoval::All(_) => Change::RemoveAllAbilities {
            except_own_grants: false,
        },
        ast::AbilityRemoval::Listed(list) => Change::RemoveKeywords {
            keywords: list
                .abilities
                .iter()
                .map(|ability| {
                    let ast::GainedAbility::Keyword(k) = ability else {
                        return Err(step("lose-abilities", &variant(ability)));
                    };
                    let ast::GainedAbilityKeyword {
                        keyword,
                        protection_attachment_exception: None,
                        cost_definition: None,
                    } = &**k
                    else {
                        return Err(step("lose-abilities", "qualified_keyword"));
                    };
                    bare_keyword_ability(keyword)
                })
                .collect::<Result<_, _>>()?,
        },
        _ => return Err(step("lose-abilities", &variant(removal))),
    };
    setter(cx, what, vec![change], duration)
}

/// CR 113.11: the recipients cannot have any of the listed abilities.
pub(super) fn forbid_abilities(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
    abilities: &[ast::KeywordInstance],
    duration: Option<&ast::Duration>,
) -> Result<Instruction, Failure> {
    let keywords = abilities
        .iter()
        .map(bare_keyword_ability)
        .collect::<Result<_, _>>()?;
    setter(
        cx,
        what,
        vec![Change::ForbidKeywords { keywords }],
        duration,
    )
}

// CR 305.2, 514.2, 613.11: this changes the rules for the controller this
// turn. Playing the resulting lands remains a normal main-phase action.
pub(super) fn land_plays(
    cx: &mut StepCx<'_>,
    allowance: &ast::LandPlayAllowance,
    duration: &ast::EffectGrantPlayPermissionDuration,
) -> Result<Instruction, Failure> {
    use ast::EffectGrantPlayPermissionDuration as D;
    if !matches!(duration, D::ThisTurn(_) | D::EndOfTurn(_)) {
        return Err(operand("land_play_duration", variant(duration)));
    }
    let ast::LandPlayAllowance { who, additional } = allowance;
    let ast::PlayerRef::You(_) = **who else {
        return Err(operand("land_play_recipient", variant(&**who)));
    };
    let ast::LandPlayAllowanceAdditional::Amount(amount) = &**additional else {
        return Err(operand("land_play_allowance", "unlimited"));
    };
    let ast::Amount::Fixed(count) = &**amount else {
        return Err(operand("land_play_allowance", variant(&**amount)));
    };
    if count.value <= 0 {
        return Err(operand("land_play_allowance", "nonpositive"));
    }
    Ok(cx.act(Verb::AdditionalLandPlays {
        player: PlayerExpr::you(cx.context),
        amount: Amount::fixed(count.value),
    }))
}

/// CR 105.3, 205.1b: whether a printed change adds to or replaces the
/// recipient's colors or subtypes ("in addition to its other colors").
pub(crate) fn change_op(op: ast::TypeChangeChosenSubtypeOperation) -> ChangeOp {
    match op {
        ast::TypeChangeChosenSubtypeOperation::Set => ChangeOp::Set,
        ast::TypeChangeChosenSubtypeOperation::Add => ChangeOp::Add,
    }
}
