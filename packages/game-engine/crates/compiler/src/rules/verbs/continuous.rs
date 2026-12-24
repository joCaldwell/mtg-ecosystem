//! CR 611.2a,c, 613.1b,e-f, 613.4b: resolved battlefield effects.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use kir::{Change, ChangeOp, CopyException, Until};

/// CR 611.2c, 613.1: one resolving continuous effect of `changes` on the
/// objects `what` captures, lasting `until`.
pub(super) fn effect(what: SetExpr, changes: Vec<Change>, until: Until) -> Verb {
    Verb::Continuous(kir::Lasting {
        hold: kir::Fixed { what, until },
        changes,
    })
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
        // CR 500.4: until that step begins.
        Some(ast::Duration::YourNextUpkeep(_)) => Some(Until::ControllerNextStep {
            step: mtg_contracts::BeginningStep::Upkeep,
        }),
        Some(ast::Duration::YourNextEndStep(_)) => Some(Until::ControllerNextStep {
            step: mtg_contracts::BeginningStep::End,
        }),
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
/// source is never on the battlefield, so its bound can't read it. A
/// mention of what the effect captures ([`names_recipient`]) is read as
/// [`Ref::Recipient`].
pub(super) fn as_long_as(
    cx: &mut StepCx<'_>,
    condition: &ast::Condition,
    recipient: Option<&SetExpr>,
) -> Option<kir::Cond> {
    let context = cx.context;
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
    use crate::compose::condition::Read;

    let reject = || step("duration", "as_long_as");
    let cx = std::cell::RefCell::new(cx);
    let object = |_: &str, what: &ast::ObjectRef, read: Read| {
        (read != Read::Was
            && recipient.is_some_and(|r| names_recipient(&mut cx.borrow_mut(), what, r)))
        .then_some(Ref::Recipient)
        .ok_or_else(reject)
    };
    let site = crate::compose::condition::Site {
        you: PlayerExpr::you(context),
        resolved: None,
        event_pattern: None,
        set: &|_, _| Err(reject()),
        amount: &|_, _| Err(reject()),
        reject: &|_| reject(),
        object: recipient.is_some().then_some(&object),
        at: crate::compose::condition::ReadAt::Duration,
        leaf: None,
        vars: &crate::compose::vars::VarIds::default(),
    };
    crate::compose::condition::lower(&site, "duration/condition", condition).ok()
}

/// CR 611.2c: whether the bound's `mention` ("that creature", "it") names
/// what the effect captures: what a choice chose, or the one permanent that
/// the step's own referent reading finds for both.
fn names_recipient(cx: &mut StepCx<'_>, mention: &ast::ObjectRef, recipient: &SetExpr) -> bool {
    match recipient {
        SetExpr::Pool {
            pool: Ref::BoundVar { .. },
        } => crate::operands::names_chosen(mention),
        SetExpr::One { object } => referent::permanent(cx, mention).is_ok_and(|o| o == *object),
        SetExpr::Past { .. } => {
            named::live(cx, mention).is_ok_and(|set| set.as_ref() == Some(recipient))
        }
        _ => false,
    }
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
    if let Ok((filter, selection)) = target_occurrence(what)
        && present_fields(filter) == ["types"]
        && matches!(filter.types.as_deref(), Some([kind]) if kind == "creature")
        && let Some(&slot) = cx.slots.get(selection)
    {
        return Ok(super::targets::announced_set(cx, slot));
    }
    // CR 611.2c, 109.2b, 400.7a: a resolved change can reach a spell; the checker
    // admits which changes may.
    printed_set(cx, what, TargetRequirement::Object)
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
    // CR 608.2d: you choose the opponent as the effect is applied.
    if matches!(who, ast::PlayerRef::AnOpponent(_)) {
        let what = objects(cx, what);
        let (what, until) = late_until(cx, duration, early, what, &unread)?;
        return Ok(Instruction::Kernel {
            node: choose_object::decide(cx, who, None, |_, player| {
                Ok(kir::Node::Do(effect(
                    what,
                    vec![Change::Controller { player }],
                    until,
                )))
            })?,
            source_block: cx.source_block,
        });
    }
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

/// CR 701.12a: the two permanents that change controllers; one operand is
/// a member of a counted occurrence (`target_group`).
pub(super) fn exchange_control(
    cx: &mut StepCx<'_>,
    what: &[ast::ObjectRef],
) -> Result<Instruction, Failure> {
    let members = what
        .iter()
        .map(|what| objects(cx, what))
        .collect::<Result<Vec<_>, _>>()?;
    let what = simultaneous::combine(members).ok_or_else(|| step("exchange-control", "what"))?;
    Ok(cx.act(Verb::ExchangeControl { what }))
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
                vec![kir::TargetKind::player(PlayerExpr::opponents(cx.context))],
            )?),
            _ => return Err(step("gain-control", "qualified_player")),
        },
        ast::PlayerRef::TargetPlayer(_) => {
            lower_player_ref(cx.program, cx.slots, who.clone(), cx.context)?
        }
        ast::PlayerRef::EachPlayer(_) => return Ok(None),
        // CR 608.2h: a player named through the event, an earlier word or
        // an object, read as the effect is applied.
        ast::PlayerRef::Controller(_)
        | ast::PlayerRef::Owner(_)
        | ast::PlayerRef::ThatPlayer(_)
        | ast::PlayerRef::They(_)
        | ast::PlayerRef::AttackingPlayer(_)
        | ast::PlayerRef::DefendingPlayer(_) => pilot_player(cx, who)?,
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
    if !players::names_each(cx, who, owned_by)? {
        return Err(step("gain-control", "owner_partition"));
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
        let of = super::tokens::copied_object(cx, original, "become")?;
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
    let mut changes = if types.is_some() || subtypes.is_some() {
        let gap = |reason: &str| step("become", reason);
        type_changes::lower(&type_changes::becomes(spec), &gap, false, &mut |_| None)?
    } else {
        vec![]
    };
    if let Some(colors) = colors {
        changes.push(Change::Colors {
            op: match in_addition {
                Some(ast::BecomeSpecInAddition::Colors) => ChangeOp::Add,
                _ => ChangeOp::Set,
            },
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
    // CR 601.2c: the recipient is announced before what its new values read.
    let (what_set, until) = captured(cx, what, duration)?;
    // CR 608.2d: a color or type chosen as the effect is applied is bound by a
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
                let gap = |reason: &str| step("modify-characteristics", reason);
                types = Some(type_changes::lower(
                    &m.change,
                    &gap,
                    false,
                    &mut |domain| {
                        chosen.is_none().then(|| {
                            let bound = vars.bind();
                            let var = bound.id();
                            chosen = Some((bound, domain));
                            var
                        })
                    },
                )?);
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
                        if chosen.is_none() && matches!(*choice.who, ast::PlayerRef::You(_)) =>
                    {
                        let bound = vars.bind();
                        let var = bound.id();
                        let maximum = match choice.quantity {
                            Quantity::One => 1,
                            Quantity::OneOrMore => 5,
                        };
                        chosen = Some((
                            bound,
                            kir::ValueDomain::Colors {
                                minimum: 1,
                                maximum,
                                except: vec![],
                            },
                        ));
                        kir::ColorsValue::Chosen {
                            of: Ref::answer(var),
                        }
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
                    // CR 611.2d: "each equal to" names the two stats.
                    value_scope: _,
                    power,
                    toughness,
                } = &**m
                else {
                    return Err(step("modify-characteristics", "base_stat_shape"));
                };
                if power.is_none() && toughness.is_none() {
                    return Err(step("modify-characteristics", "missing_base_stats"));
                }
                base = Some(base_stats(cx, power.as_deref(), toughness.as_deref())?);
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
                        _ => {
                            let recipe = gain_abilities::keyword(ability, cx.source_block)?;
                            let (names, abilities) = recipe.given()?;
                            granted.extend(names);
                            quoted.extend(
                                (abilities.into_iter())
                                    .map(|ability| Change::GrantAbility { ability }),
                            );
                        }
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
    let instruction = cx.act(effect(what_set, changes, until));
    let Instruction::Kernel { node, .. } = &instruction;
    if stated_as.is_some()
        && crate::references::objects_step(what).is_some()
        && (!kir::reads_past(node) || chosen.is_some() || duration.is_some())
    {
        return Err(step("modify-characteristics", "entry_timing"));
    }
    let Some((bound, kind)) = chosen else {
        return Ok(instruction);
    };
    let Instruction::Kernel { node, source_block } = instruction;
    Ok(Instruction::Kernel {
        node: kir::Node::Choose {
            var: bound.id(),
            chooser: kir::ChoiceBy::decision(PlayerExpr::you(cx.context)),
            domain: kir::ChoiceDomain::Value { kind },
            body: Box::new(node),
            keep: None,
        },
        source_block,
    })
}

/// CR 611.2e: the block account bound the statement to this Move's
/// successor. Keep its instruction address and produce no later setter.
pub(super) fn on_entry(
    program: &mut SpellProgram,
    instruction: Instruction,
) -> Result<(), Failure> {
    let gap = || step("modify-characteristics", "entry_result");
    let Instruction::Kernel {
        node:
            kir::Node::Do(Verb::Continuous(kir::Lasting {
                hold:
                    kir::Fixed {
                        what:
                            SetExpr::Past {
                                of: kir::Past::Kept { id },
                                reached: Some(kir::ZoneExpr::Battlefield),
                                ..
                            },
                        until: Until::Indefinite,
                    },
                changes,
            })),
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
    if *block != source_block {
        return Err(gap());
    }
    if changes.iter().any(|change| matches!(change, Change::AddKeywords { keywords } if keywords.has(KeywordAbility::Haste))) {
        return Err(step("modify-characteristics", "entry_haste"));
    }
    let Some(kir::Destination::Battlefield { changes: given, .. }) = entering(moved) else {
        return Err(gap());
    };
    given.extend(changes);
    Ok(())
}

/// Whether a step lowered alone is `whole`, which a later sentence may have
/// told how its card enters ([`on_entry`]).
pub(crate) fn same_but_entry(step: &kir::Node, whole: &kir::Node) -> bool {
    let plain = |node: &kir::Node| {
        let mut node = node.clone();
        if let Some(kir::Destination::Battlefield { changes, .. }) = entering(&mut node) {
            changes.clear();
        }
        node
    };
    step == whole || plain(step) == plain(whole)
}

/// Where the one move of an instruction puts its cards, offered or chosen.
fn entering(node: &mut kir::Node) -> Option<&mut kir::Destination> {
    match node {
        kir::Node::Do(Verb::Move { to, .. }) => Some(to),
        kir::Node::Optional { node, .. }
        | kir::Node::Choose { body: node, .. }
        | kir::Node::ForEach { body: node, .. } => entering(node),
        _ => None,
    }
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
        duration,
    } = action
    else {
        return Err(step("set-pt", "qualified_base_stats"));
    };
    let (what, until) = captured(cx, what, duration.as_deref())?;
    let mut changes = vec![];
    if all_types {
        changes.push(Change::AllCreatureTypes);
    }
    changes.push(base_stats(cx, Some(power), Some(toughness))?);
    Ok(cx.act(effect(what, changes, until)))
}

/// CR 107.1b, 608.2h, 611.2d, 613.4b: base stats, each read once as the
/// effect begins and the same for every recipient. One printed value sets
/// both ("an X/X").
fn base_stats(
    cx: &mut StepCx<'_>,
    power: Option<&ast::Amount>,
    toughness: Option<&ast::Amount>,
) -> Result<Change, Failure> {
    let mut stat = |amount: &ast::Amount| match amount {
        ast::Amount::Fixed(_) => fixed_stat(amount).map(Amount::fixed),
        read => pilot_amount(cx, read),
    };
    let shared = power == toughness;
    let power = power.map(&mut stat).transpose()?;
    Ok(Change::SetPowerToughness {
        toughness: if shared {
            power.clone()
        } else {
            toughness.map(stat).transpose()?
        },
        power,
    })
}

/// CR 611.2a-c: a setter for its printed duration; none is indefinite. The
/// checker's [`Until::admits`] decides which it admits.
fn setter(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
    changes: Vec<Change>,
    duration: Option<&ast::Duration>,
) -> Result<Instruction, Failure> {
    let (what, until) = captured(cx, what, duration)?;
    Ok(cx.act(effect(what, changes, until)))
}

/// CR 611.2c: the objects a setter captures and how long it lasts.
fn captured(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
    duration: Option<&ast::Duration>,
) -> Result<(SetExpr, Until), Failure> {
    let unread = || {
        operand(
            "characteristic_duration",
            duration.map_or_else(String::new, variant),
        )
    };
    let early = early_until(cx, duration, &unread)?;
    let what = objects(cx, what);
    late_until(cx, duration, early, what, &unread)
}

/// CR 113.10, 613.1f: remove all abilities or just the listed keywords.
pub(super) fn lose_abilities(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
    removal: &ast::AbilityRemoval,
    duration: Option<&ast::Duration>,
) -> Result<Instruction, Failure> {
    let change = match removal {
        ast::AbilityRemoval::All(_) => Change::RemoveAllAbilities,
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
        // CR 608.2d: "loses your choice of [keyword] or [keyword]".
        ast::AbilityRemoval::Choice(choice) if matches!(&*choice.count, ast::Amount::Fixed(one) if one.value == 1) =>
        {
            let announced = cx.program.targets.len();
            let chooser = pilot_player(cx, &choice.who)?;
            return choices::choose_one(cx, chooser, announced, &choice.options, |cx, keyword| {
                let keywords = vec![bare_keyword_ability(keyword)?];
                setter(
                    cx,
                    what,
                    vec![Change::RemoveKeywords { keywords }],
                    duration,
                )
            });
        }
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
