//! Resolving effect steps (CR 608.2): sentences of spell and ability
//! programs. One module per verb lowers its AST step; [`lower_action`] is the
//! dispatch table keyed by the step's AST `effect` tag. A step whose verb has
//! no module, or whose operands a module does not represent, is rejected
//! under its own code (`verb:<effect>:<detail>` or `operand:<kind>:<shape>`).
use super::*;
use crate::step_shape::{PlainMove, is_evaluated, plain_move, reads_x};

mod add_phases;
mod attach;
pub(crate) use attach::attach_to_result;
pub(crate) mod card_result;
mod choose_object;
mod coin;
mod combat;
mod continuous;
mod copy_card;
mod copy_spell;
mod counter;
mod counters;
mod damage;
mod destroy;
mod discard;
mod draw;
mod exile;
mod referent;
mod retarget;
pub(crate) use continuous::change_op;
pub(crate) use exile::exile_until_cast;
pub(crate) use gain_abilities::keyword as gained_keyword;
pub(crate) use install::{cast_keyword_name, cast_keyword_operands};
mod emblem;
mod for_each;
mod gain_abilities;
mod game_result;
mod install;
mod keyword_actions;
mod library;
mod life;
pub(crate) mod look;
mod manifest;
mod mill;
mod move_zone;
mod phasing;
mod piles;
mod play_card;
mod play_permission;
pub(crate) mod prevention;
pub(crate) use play_card::{MoveExile, move_exile};
pub(crate) use prevention::damage_kind;
mod pump;
mod random;
mod regenerate;
mod return_to_hand;
pub(crate) mod reveal;
mod sacrifice;
mod selection;
mod simultaneous;
mod tap;
mod target_group;
pub(crate) use target_group::{plain_distribution, unqualified_distribution};
mod tokens;
mod transform;
mod vote;

/// What every verb lowerer reads besides its own step.
pub(crate) struct StepCx<'a> {
    pub program: &'a mut SpellProgram,
    pub slots: &'a mut BTreeMap<String, u32>,
    /// CR 603.2: the trigger's event roles.
    pub event: EventRoles,
    /// CR 201.5, 700.7: the trigger's event object is the source itself.
    pub event_is_source: bool,
    pub spell_source: bool,
    /// CR 700.2: the current mode's first target and instruction.
    pub floor: Floor,
    /// CR 608.2c: the object performing this step ("this creature deals
    /// damage equal to its power"), which its own "its" means.
    pub subject: Option<Ref>,
    pub context: Context,
    pub source_block: u32,
    /// CR 107.3, 608.2h: the sentence's bound X ("where X is ..."), offered
    /// only to a step that reads X. Its lowerer must consume it, and every
    /// announced-X site must take `x.is_none()` (one flag covers the step).
    pub x: Option<kir::Amount>,
    /// The lowerer read [`Self::x`] for every X the step prints.
    pub x_consumed: bool,
    pub result_from: Option<usize>,
    pub captured_result: Option<u32>,
    pub captured_event_object: Option<kir::EventObjectRole>,
    /// CR 603.7c: the account slot of the creator's captured target.
    pub captured_target: Option<i64>,
    /// CR 113.6m: the ability functions from its card's graveyard or hand,
    /// so its own move "from your graveyard" or "from your hand" lowers.
    pub own_zone_source: bool,
    /// The ability's bound-variable ids.
    pub vars: &'a VarIds,
    /// CR 601.2c: the member variable a per-player target's "that player"
    /// names; such a filter reads [`Ref::PickPlayer`] instead.
    pub pick_player: Option<u32>,
    /// Lexical binding for a permanent operand chosen during this step.
    choice: Option<(u32, PlayerExpr, kir::ChoiceDomain)>,
}

impl StepCx<'_> {
    fn bind_optional_target_group(
        &mut self,
        what: &ast::ObjectRef,
    ) -> Result<Option<u32>, Failure> {
        let Ok((printed, ..)) = crate::operands::object_target_occurrence(what) else {
            return Ok(None);
        };
        let reads = target_reads(self, printed, None);
        bind_optional_target_group(self.program, self.slots, what, &reads)
    }

    pub(crate) fn act(&self, verb: Verb) -> Instruction {
        Instruction::act(verb, self.source_block)
    }
    /// The bound X, marking it consumed. A caller uses it for every X of
    /// its step.
    pub(crate) fn bound_x(&mut self) -> Option<kir::Amount> {
        self.x_consumed |= self.x.is_some();
        self.x.clone()
    }
}

/// CR 608.2h: a bound X is read as each reading step is performed. When
/// several steps read it, every step from the first reader up to the last
/// one must be a draw, life change or damage, which move no permanent or
/// graveyard card and change no power, so each read sees the same number.
/// A count of your hand changes as you draw and is read by one step only.
/// "Damage changes no power" holds only while wither, infect and loyalty
/// damage stay unmodelled; admitting them must narrow this list.
fn stable_rereads(steps: &[ast::Effect], reads_x: &[bool], x: &kir::Amount) -> Result<(), Failure> {
    let readers: Vec<_> = reads_x
        .iter()
        .enumerate()
        .filter_map(|(index, &reads)| reads.then_some(index))
        .collect();
    let (Some(&first), Some(&last)) = (readers.first(), readers.last()) else {
        return Err(unsupported("bindings", "unused X"));
    };
    if first == last {
        return Ok(());
    }
    if x.counts_hand()
        || !steps[first..last].iter().all(|step| {
            matches!(
                step,
                ast::Effect::Draw(_) | ast::Effect::Variant99(_) | ast::Effect::Damage(_)
            )
        })
    {
        return Err(operand("bindings", "reread_after_change"));
    }
    Ok(())
}

/// CR 102.2, 102.3, 806.1, 903.2: "each other player" is a player-set word:
/// the each-player base with only "other", every player but the block's
/// controller.
pub(crate) fn each_other_player(player: &ast::PlayerRef) -> bool {
    let ast::PlayerRef::Filtered(filtered) = player else {
        return false;
    };
    filtered.random.is_none()
        && matches!(*filtered.base, ast::PlayerRef::EachPlayer(_))
        && crate::operands::player_filter_fields(&filtered.filter) == ["other"]
}

/// CR 115.10a, 608.2d: only printed targets announce slots. A set
/// selected during resolution acts as a single operand of the verb.
fn printed_set(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
    requirement: TargetRequirement,
) -> Result<SetExpr, Failure> {
    match what {
        ast::ObjectRef::Filter(selection) => Ok(SetExpr::Pool {
            pool: choose_permanents(cx, selection, PlayerExpr::you(cx.context))?,
        }),
        _ => printed_target(cx, what, requirement).map(SetExpr::target),
    }
}

/// CR 608.2c-d, 609.3: keep the binding in scope through this step.
/// Only "up to" changes the minimum. The control peel owns "you may".
fn choose_permanents(
    cx: &mut StepCx<'_>,
    selection: &ast::ObjectRefFilter,
    chooser: PlayerExpr,
) -> Result<Ref, Failure> {
    let ast::ObjectRefFilter {
        filter,
        count,
        up_to,
        group_constraints: None,
        random: None,
    } = selection
    else {
        return Err(operand("permanent_choice", "qualified"));
    };
    if cx.choice.is_some() {
        return Err(operand("permanent_choice", "multiple"));
    }
    let n = crate::operands::fixed_count(count)
        .filter(|n| *n > 0)
        .map(i64::from)
        .ok_or_else(|| operand("permanent_choice", "count"))?;
    let domain = kir::ChoiceDomain::Objects {
        set: SetExpr::battlefield(if chooser.is_you() {
            board_filter(filter, cx.context, false)?
        } else {
            named_board_filter(cx, filter)?
        }),
        minimum: Amount::fixed(if *up_to == Some(true) { 0 } else { n }),
        maximum: Amount::fixed(n),
    };
    let id = cx.vars.bind().hold();
    cx.choice = Some((id, chooser, domain));
    Ok(Ref::BoundVar { id })
}

/// CR 601.2c, 608.2b: a printed target, with the player its filter's
/// "that player" or "defending player" resolved to.
fn printed_target(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
    requirement: TargetRequirement,
) -> Result<u32, Failure> {
    let controller = match crate::operands::target_occurrence(what) {
        Ok((printed, ..)) => printed_controller(cx, printed, None)?,
        Err(_) => None,
    };
    // CR 601.2c: "that player" in a per-player pick is the pick's player.
    let controller = match controller {
        Some(PlayerExpr::Is {
            who: Ref::BoundVar { id },
        }) if cx.pick_player == Some(id) => Some(PlayerExpr::Is {
            who: Ref::PickPlayer,
        }),
        other => other,
    };
    let reads = match crate::operands::target_occurrence(what) {
        Ok((printed, ..)) => target_reads(cx, printed, controller.as_ref()),
        Err(_) => TargetReads::new(cx.context, cx.x.is_none()),
    };
    bind_printed_target(cx.program, cx.slots, what, requirement, &reads)
}

/// CR 601.2c, 608.2b: what a target's printed description reads. "That
/// spell" resolves through the block account, so `printed` is the account's
/// own node; another object's stat is not read when targets are chosen.
fn target_reads<'a>(
    cx: &StepCx<'_>,
    printed: &ast::ObjectFilter,
    controller: Option<&'a PlayerExpr>,
) -> TargetReads<'a> {
    let event_stat = |amount: &ast::Amount| match crate::operands::measured_attribute(amount)? {
        (object @ (ast::ObjectRef::That(_) | ast::ObjectRef::It(_)), stat) => {
            match referent::resolve(cx, object).ok()? {
                object @ Ref::EventObject { .. } => Some(Amount::StatOf { object, stat }),
                _ => None,
            }
        }
        _ => None,
    };
    TargetReads {
        controller,
        measured: printed
            .properties
            .iter()
            .flatten()
            .map(|property| event_stat(&property.comparison.value))
            .collect(),
        ..TargetReads::new(cx.context, cx.x.is_none())
    }
}

/// CR 115.2, 601.2c: a printed target card in a graveyard.
fn graveyard_target(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
    own_only: bool,
) -> Result<u32, Failure> {
    let (printed, ..) = crate::operands::target_occurrence(what)?;
    let reads = target_reads(cx, printed, None);
    bind_graveyard_target(cx.program, cx.slots, what, own_only, &reads)
}

/// The zone a target prints, other than the battlefield a permanent is on.
fn printed_target_zone(what: &ast::ObjectRef) -> Option<&ast::ZoneRef> {
    match what {
        ast::ObjectRef::Target(target) => crate::operands::target_zone(&target.filter)
            .filter(|zone| !crate::operands::battlefield(zone)),
        _ => None,
    }
}

/// CR 115.2: a target is a permanent unless its description names another
/// zone.
fn zoned_target(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
    requirement: TargetRequirement,
) -> Result<SetExpr, Failure> {
    if printed_target_zone(what).is_some() {
        graveyard_target(cx, what, false).map(SetExpr::target)
    } else {
        printed_set(cx, what, requirement)
    }
}

fn pilot_player(cx: &mut StepCx<'_>, who: &ast::PlayerRef) -> Result<PlayerExpr, Failure> {
    if let Some(path) = crate::references::player_path(who)
        && let Some(id) = cx.vars.named(&path)
    {
        return Ok(PlayerExpr::Is {
            who: Ref::BoundVar { id },
        });
    }
    match who {
        // CR 508.3b: the declaring opponent attacking the enchanted player.
        who if crate::compose::attached_player::attacking_opponent(who) => {
            referent::player(cx, who)?
                .filter(|p| *p == PlayerExpr::event(kir::EventPlayerRole::AttackingOpponent))
                .ok_or_else(|| operand("player", "attacking_opponent"))
        }
        // CR 608.2c, 608.2h: "that player" or "they" is the player the
        // block account resolved it to.
        ast::PlayerRef::ThatPlayer(_)
        | ast::PlayerRef::They(_)
        | ast::PlayerRef::AttackingPlayer(_)
        | ast::PlayerRef::DefendingPlayer(_) => {
            referent::player(cx, who)?.ok_or_else(|| operand("player", "unresolved"))
        }
        ast::PlayerRef::Controller(relation) => Ok(PlayerExpr::ControllerOf {
            object: pilot_object(cx, &relation.of)?,
        }),
        ast::PlayerRef::Owner(relation) => Ok(PlayerExpr::OwnerOf {
            object: pilot_object(cx, &relation.of)?,
        }),
        ast::PlayerRef::EachPlayer(_) => Ok(PlayerExpr::EachPlayer),
        ast::PlayerRef::Filtered(filtered)
            if let Some(read) = card_result::player_result_read(filtered) =>
        {
            card_result::reported_players(cx, who, filtered, read)
        }
        ast::PlayerRef::Filtered(filtered) => {
            use kir::EventPlayerRole::DamagedPlayer;
            let excluded = match crate::operands::player_filter_fields(&filtered.filter).as_slice()
            {
                ["other"] if each_other_player(who) => Some(PlayerExpr::you(cx.context)),
                ["other"]
                    if matches!(*filtered.base, ast::PlayerRef::EachOpponent(_))
                        && cx.event.supplies(DamagedPlayer) =>
                {
                    Some(PlayerExpr::event(DamagedPlayer))
                }
                ["otherThan"] => match filtered.filter.other_than.as_deref() {
                    Some(player @ ast::PlayerRef::TargetPlayer(_)) => {
                        Some(pilot_player(cx, player)?)
                    }
                    _ => return Err(operand("player", "other_than")),
                },
                _ => None,
            };
            crate::operands::filtered_players(filtered, cx.context, cx.vars, excluded)
        }
        ast::PlayerRef::Group(group) if listed_player_group(group) => Ok(PlayerExpr::Union {
            members: group
                .members
                .iter()
                .map(|player| pilot_player(cx, player))
                .collect::<Result<_, _>>()?,
        }),
        ast::PlayerRef::EachOpponentOf(relative) => {
            let player = pilot_player(cx, &relative.of)?;
            if player.is_group() {
                return Err(operand("player", "opponents_of:multiple_players"));
            }
            Ok(PlayerExpr::opponents_of(player))
        }
        ast::PlayerRef::TargetOpponent(target) => match target.as_ref() {
            ast::PlayerRefTargetOpponent {
                count: None,
                up_to: None,
                random: None,
                selection_id: Some(id),
            } => Ok(PlayerExpr::target(bind_target(
                cx.program,
                cx.slots,
                id,
                TargetDomain::OpponentPlayer,
            )?)),
            _ => Err(operand("player", "target_opponent:qualified")),
        },
        who => lower_player_ref(cx.program, cx.slots, who.clone(), cx.context),
    }
}

/// CR 608.2c: a controller and an opponent cannot be the same player, so
/// the printed occurrences can be lowered as a set. The block account
/// proves that "that player" is an opponent (`Walker::player_antecedent`).
pub(crate) fn listed_player_group(group: &ast::PlayerRefGroup) -> bool {
    use ast::PlayerRef::{TargetOpponent, ThatPlayer, You};
    matches!(
        group.members.as_slice(),
        [You(_), TargetOpponent(_) | ThatPlayer(_)] | [TargetOpponent(_) | ThatPlayer(_), You(_)]
    )
}

/// CR 608.2d: the direct subject decides unless the printed clause
/// supplies a separate chooser.
fn check_optional_chooser(
    effect: &str,
    optional: bool,
    who: &ast::PlayerRef,
    decided_by: Option<&ast::PlayerRef>,
) -> Result<(), Failure> {
    if optional && !matches!(decided_by.unwrap_or(who), ast::PlayerRef::You(_)) {
        return Err(unsupported("compose.control", "optional_chooser"));
    }
    if !optional && decided_by.is_some() {
        return Err(step(effect, "qualified"));
    }
    Ok(())
}

/// CR 301.5f, 303.4m: "equipped <noun>", "enchanted <noun>" and "fortified
/// land" in a permanent's ability name the object its source is attached
/// to. The block account proved the mention, including the source's
/// last-known host once its trigger event or a cost moved it (CR 113.7a,
/// 608.2h). A spell is attached to nothing. A creature requirement is
/// checked against the printed noun.
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
pub(super) fn attached_host(
    cx: &StepCx<'_>,
    object: &ast::ObjectRef,
    requirement: TargetRequirement,
) -> Result<Option<Ref>, Failure> {
    let noun = match object {
        ast::ObjectRef::Variant29(host) => host.noun.as_str(),
        ast::ObjectRef::Fortified(_) => "land",
        _ => return Ok(None),
    };
    if cx.context == Context::Spell {
        return Err(operand("object", "attached:spell"));
    }
    if noun != "creature"
        && let Some(detail) = requirement.noncreature_rejection()
    {
        return Err(operand("object", format!("attached:{detail}")));
    }
    Ok(Some(Ref::AttachedTo))
}

/// An object an operand reads (its controller, owner, counters or a
/// characteristic). The source's last-known facts are kept; its host's are
/// not, so a host read rejects at `operand:object:variant29`.
fn pilot_object(cx: &mut StepCx<'_>, object: &ast::ObjectRef) -> Result<Ref, Failure> {
    match object {
        // CR 201.5a: inside a quoted ability the card's name is the grantor.
        ast::ObjectRef::SelfObject(_) if crate::references::grantor(object) => {
            grantor_allowed()?;
            Ok(Ref::Grantor)
        }
        ast::ObjectRef::SelfObject(_) if crate::references::in_quoted() => {
            Err(operand("object", "quoted:self"))
        }
        ast::ObjectRef::This(_) | ast::ObjectRef::SelfObject(_) => Ok(Ref::Source),
        ast::ObjectRef::Target(_) => Ok(Ref::Target {
            slot: printed_target(cx, object, TargetRequirement::Permanent)?,
        }),
        ast::ObjectRef::It(_) | ast::ObjectRef::That(_) => referent::resolve(cx, object),
        // CR 601.2h, 602.2b: the one object the invocation's cost acted on,
        // a spell's additional cost or an ability's, as the account linked
        // it; the checker admits it only where the cost records exactly one
        // object.
        ast::ObjectRef::Related(_) if crate::references::names_cost(object) => {
            Ok(Ref::CostResult {
                role: kir::StepRole::Objects,
            })
        }
        ast::ObjectRef::Related(_)
            if crate::references::object(object).and_then(|r| r.event_object_role())
                == Some(kir::EventObjectRole::Sacrificed) =>
        {
            referent::resolve(cx, object)
        }
        _ => Err(operand("object", variant(object))),
    }
}

/// The object an amount measures (CR 608.2h): the one object an earlier
/// step or the cost left in a public zone, or any object operand.
fn measured_object(cx: &mut StepCx<'_>, object: &ast::ObjectRef) -> Result<Ref, Failure> {
    match card_result::measured_result(cx, object)? {
        Some(measured) => Ok(measured),
        None => pilot_object(cx, object),
    }
}

/// CR 608.2h: the printed filter's comparisons with an object's power,
/// toughness or mana value, read as the step is performed; `copy` (a clone
/// of `printed`) loses them. Amounts lower from `printed`, whose nodes the
/// referent account knows.
fn measured_properties(
    cx: &mut StepCx<'_>,
    printed: &ast::ObjectFilter,
    copy: &mut ast::ObjectFilter,
    relative_player: Option<&PlayerExpr>,
) -> Result<Vec<Atom>, Failure> {
    // CR 608.2h: a sentence's bound X ("where X is ...") is measured here,
    // read once through `bound_x`; an unbound X stays the announced X.
    let bound = cx.x.is_some();
    let measured = |property: &ast::PropertyConstraint| match &*property.comparison.value {
        ast::Amount::Attribute(_) => true,
        ast::Amount::X(_) => bound,
        _ => false,
    };
    if let Some(properties) = copy.properties.as_mut() {
        properties.retain(|property| !measured(property));
        if properties.is_empty() {
            copy.properties = None;
        }
    }
    printed
        .properties
        .iter()
        .flatten()
        .filter(|property| measured(property))
        .map(|property| {
            let value = pilot_amount_relative(cx, &property.comparison.value, relative_player)?;
            crate::operands::measured_property(property, value)
        })
        .collect()
}

/// CR 608.2c,h: resolve the player on the printed occurrence before
/// copying the remaining terms. Target and board filters audit it separately.
fn printed_controller(
    cx: &mut StepCx<'_>,
    printed: &ast::ObjectFilter,
    relative: Option<&PlayerExpr>,
) -> Result<Option<PlayerExpr>, Failure> {
    let Some(who) = printed.controlled_by.as_deref() else {
        return (printed.control == Some(ast::ObjectFilterControl::ThatPlayer))
            .then(|| referent::filter_controller(cx, printed))
            .transpose();
    };
    if printed.control.is_some() {
        return Err(operand("filter", "controlled_by"));
    }
    if let (ast::PlayerRef::They(_), Some(subject)) = (who, relative) {
        return Ok(Some(subject.clone()));
    }
    pilot_player(cx, who).map(Some)
}

/// Both printed forms require the block account's exact player.
fn names_controller(filter: &ast::ObjectFilter) -> bool {
    filter.controlled_by.is_some() || filter.control == Some(ast::ObjectFilterControl::ThatPlayer)
}

/// CR 608.2h: a board query without its own relative subject may name
/// only an announced player, an event player, a chosen opponent or the enclosing pick's player.
/// Relative actions keep their own member and group bindings.
fn named_board_filter(cx: &mut StepCx<'_>, printed: &ast::ObjectFilter) -> Result<Pred, Failure> {
    let filter = pilot_filter_relative(cx, printed, None)?;
    for atom in &filter.0 {
        if let Atom::ControlledBy { player } = atom
            && !player.is_target()
            && !player.is_event_player()
            && !matches!(player, PlayerExpr::Is { who: Ref::BoundVar { id } } if cx.pick_player == Some(*id) || cx.vars.chosen_opponent(*id))
        {
            return Err(operand("filter", "controlled_by"));
        }
    }
    Ok(filter)
}

fn pilot_filter_relative(
    cx: &mut StepCx<'_>,
    printed: &ast::ObjectFilter,
    relative_player: Option<&PlayerExpr>,
) -> Result<Pred, Failure> {
    let controller = printed_controller(cx, printed, relative_player)?;
    let mut filter = printed.clone();
    if controller.is_some() {
        filter.control = None;
        filter.controlled_by = None;
    }
    let relation = shared_value(printed, &mut filter, |what| {
        let object = referent::resolve(cx, what)?;
        Ok(SetExpr::One { object })
    })?;
    let excluded = referent::excluded_other(cx, printed, &mut filter)?;
    let other = match filter.other.take() {
        Some(false) => return Err(operand("filter", "other:false")),
        Some(true) => true,
        None => false,
    };
    // CR 400.7: "that entered this turn" is the candidate's own entry.
    let entered = filter
        .zone_change_history
        .take()
        .map(|clause| crate::operands::zone_change_history(&clause, None, "filter"))
        .transpose()?;
    let measured = measured_properties(cx, printed, &mut filter, relative_player)?;
    let mut result = lower_filter(&filter, cx.context)?;
    result.0.extend(relation);
    result.0.extend(entered);
    result.0.extend(measured);
    if let Some(player) = controller {
        result.0.push(Atom::ControlledBy { player });
    }
    if other {
        result.0.push(Atom::IsNot {
            object: Ref::Source,
        });
    }
    result
        .0
        .extend(excluded.map(|object| Atom::IsNot { object }));
    Ok(result)
}

fn pilot_board_set(
    cx: &mut StepCx<'_>,
    set: &ast::ObjectRef,
    relative_player: Option<&PlayerExpr>,
) -> Result<SetExpr, Failure> {
    let filter = match set {
        ast::ObjectRef::All(set) => &set.filter,
        ast::ObjectRef::Each(set) => &set.filter,
        _ => return Err(operand("set", variant(set))),
    };
    Ok(SetExpr::battlefield(pilot_filter_relative(
        cx,
        filter,
        relative_player,
    )?))
}

/// CR 404.1, 608.2h: the matching cards in the named public graveyard(s).
/// Returns no set for an operand without an explicit graveyard.
fn graveyard_set(cx: &mut StepCx<'_>, what: &ast::ObjectRef) -> Result<Option<SetExpr>, Failure> {
    let filter = match what {
        ast::ObjectRef::All(set) => &set.filter,
        ast::ObjectRef::Each(set) => &set.filter,
        _ => return Ok(None),
    };
    graveyard_filter(cx, filter, None)
}

fn graveyard_filter(
    cx: &mut StepCx<'_>,
    filter: &ast::ObjectFilter,
    mover: Option<PlayerExpr>,
) -> Result<Option<SetExpr>, Failure> {
    use ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner as Owner;
    let Some(zone) = filter
        .zone
        .as_deref()
        .filter(|zone| zone.zone == ast::Zone::Graveyard)
    else {
        return Ok(None);
    };
    if zone.depth.is_some() || zone.position.is_some() {
        return Err(operand("set", "graveyard_position"));
    }
    let zone = match zone.owner.as_deref() {
        // CR 404.1: each player's own graveyard, which the caller proved
        // ([`referent::each_graveyard`]), is every graveyard.
        Some(Owner::Their) if mover == Some(PlayerExpr::EachPlayer) => kir::ZoneExpr::Graveyards,
        Some(Owner::Their | Owner::ThatPlayer) if let Some(of) = mover => {
            kir::ZoneExpr::Graveyard { of }
        }
        Some(Owner::Your) => kir::ZoneExpr::Graveyard {
            of: PlayerExpr::you(cx.context),
        },
        Some(Owner::AllPlayers | Owner::Any | Owner::EachPlayer) => kir::ZoneExpr::Graveyards,
        Some(Owner::PlayerRef(player))
            if matches!(
                &**player,
                ast::PlayerRef::TargetPlayer(_) | ast::PlayerRef::TargetOpponent(_)
            ) =>
        {
            kir::ZoneExpr::Graveyard {
                of: pilot_player(cx, player)?,
            }
        }
        _ => return Err(operand("set", "graveyard_owner")),
    };
    let mut filter = filter.clone();
    let printed = filter.zone.take();
    // CR 400.7, 700.4: "put there from the battlefield this turn".
    let departed = filter
        .zone_change_history
        .take()
        .map(|clause| crate::operands::zone_change_history(&clause, printed.as_deref(), "filter"))
        .transpose()?;
    let mut filter = lower_card_filter(&filter)?;
    filter.0.extend(departed);
    Ok(Some(SetExpr::Matching { zone, filter }))
}

/// CR 608.2h: a set naming another object or a controller needs the
/// step's references. Keep the ordinary "for each" rules for plain filters.
fn board_for_each(
    cx: &mut StepCx<'_>,
    filter: &ast::ObjectFilter,
    factor: &ast::Amount,
) -> Result<Amount, Failure> {
    if filter.characteristic_relations.is_some() {
        pilot_each_filter(cx, filter, factor, None)
    } else if names_controller(filter) {
        per_count(factor, named_board_count(cx, filter)?)
    } else {
        lower_for_each(filter, factor, cx.context)
    }
}

fn named_board_count(cx: &mut StepCx<'_>, of: &ast::ObjectFilter) -> Result<Amount, Failure> {
    lower_count_with(of, cx.context, None, |filter| {
        named_board_filter(cx, filter)
    })
}

fn pilot_each_filter(
    cx: &mut StepCx<'_>,
    filter: &ast::ObjectFilter,
    factor: &ast::Amount,
    subject: Option<&PlayerExpr>,
) -> Result<Amount, Failure> {
    per_count(factor, pilot_count(cx, filter, subject)?)
}

fn per_count(factor: &ast::Amount, count: Amount) -> Result<Amount, Failure> {
    let factor = fixed_positive_amount(factor)?;
    Ok(if factor == Quantity::from(1) {
        count
    } else {
        Amount::Times {
            factor,
            of: Box::new(count),
        }
    })
}

fn pilot_count(
    cx: &mut StepCx<'_>,
    of: &ast::ObjectFilter,
    subject: Option<&PlayerExpr>,
) -> Result<Amount, Failure> {
    use ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner as Owner;
    if let Some(chosen) = &of.chosen_type
        && crate::operands::chosen_value_bound()
    {
        if of.zone.is_some() {
            return Err(operand("result", "qualified_chosen_type"));
        }
        let mut filter = of.clone();
        filter.chosen_type = None;
        let filter = crate::references::copied(of, filter);
        let mut pred = pilot_filter_relative(cx, &filter, subject)?;
        pred.0.push(crate::operands::read_chosen_value(chosen)?);
        return Ok(Amount::Count {
            set: SetExpr::battlefield(pred),
        });
    }
    // CR 608.2c, 608.2h: "they controlled" in a group member's count names
    // that member, read against each result's last-known controller.
    if let (Some(ast::PlayerRef::They(_)), Some(member)) = (of.controlled_by.as_deref(), subject)
        && matches!(
            of.relation.as_deref(),
            Some(ast::ObjectRelation::EventResult(_))
        )
    {
        let mut unowned = of.clone();
        unowned.controlled_by = None;
        if let Some(Amount::Count {
            set:
                SetExpr::Result {
                    step,
                    mut filter,
                    destination,
                },
        }) = card_result::linked_count(cx, &unowned)?
        {
            filter.0.push(Atom::ControlledBy {
                player: member.clone(),
            });
            return Ok(Amount::Count {
                set: SetExpr::Result {
                    step,
                    filter,
                    destination,
                },
            });
        }
    }
    if let Some(amount) = card_result::linked_count(cx, of)? {
        return Ok(amount);
    }
    // CR 402.3, 404.1, 608.2h: count the named owner's zone. The account
    // resolves a possessive independently of this instruction's subject.
    let owner = match of.zone.as_deref() {
        Some(ast::ZoneRef {
            zone: ast::Zone::Graveyard | ast::Zone::Hand,
            owner: Some(owner),
            depth: None,
            position: None,
        }) => match &**owner {
            Owner::PlayerRef(who) => Some(pilot_player(cx, who)?),
            Owner::Their | Owner::ThatPlayer => referent::zone_owner(cx, of)?,
            _ => None,
        },
        _ => None,
    };
    lower_count_with(of, cx.context, owner, |filter| {
        pilot_measure_filter(cx, filter, subject)
    })
}

fn pilot_measure_filter(
    cx: &mut StepCx<'_>,
    filter: &ast::ObjectFilter,
    subject: Option<&PlayerExpr>,
) -> Result<Pred, Failure> {
    // "Each player ... they control" needs a separate read per member,
    // whereas this operand is one shared quantity (CR 608.2c,h).
    if subject.is_some_and(PlayerExpr::is_group)
        && matches!(
            filter.controlled_by.as_deref(),
            Some(ast::PlayerRef::They(_))
        )
    {
        return Err(operand("filter", "per_player_controller"));
    }
    // A step's "you" is second person. Its third-person count filter
    // can refer to an event player and cannot inherit that local "you".
    pilot_filter_relative(cx, filter, subject.filter(|player| !player.is_you()))
}

fn pilot_amount(cx: &mut StepCx<'_>, amount: &ast::Amount) -> Result<Amount, Failure> {
    pilot_amount_relative(cx, amount, None)
}

fn pilot_amount_relative(
    cx: &mut StepCx<'_>,
    amount: &ast::Amount,
    subject: Option<&PlayerExpr>,
) -> Result<Amount, Failure> {
    match amount {
        ast::Amount::Fixed(number) if number.value >= 0 => Ok(Amount::fixed(number.value)),
        ast::Amount::X(_) => Ok(cx.bound_x().unwrap_or_else(Amount::announced_x)),
        ast::Amount::KickerCount(count) => {
            let object = pilot_object(cx, &count.of)?;
            if object != Ref::Source
                && !(cx.event_is_source
                    && matches!(
                        object,
                        Ref::EventObject {
                            role: kir::EventObjectRole::Entered
                        }
                    ))
            {
                return Err(operand("amount", "unlinked-kicker-count"));
            }
            Ok(Amount::CostPayments {
                identity: mtg_contracts::KICKER_COST.into(),
            })
        }
        ast::Amount::DiceResult(result) => crate::operands::read_die_result(result),
        ast::Amount::VoteCount(count) => crate::operands::read_vote_count(&count.choice),
        ast::Amount::Variant(event) if let ast::AmountVariant::CoinFlip(wins) = event.as_ref() => {
            coin::wins(cx, wins)
        }
        ast::Amount::ThatMuch(_) => card_result::counted(cx, amount),
        ast::Amount::PerPlayerExtremum(extremum) => card_result::greatest_discarded(cx, extremum),
        ast::Amount::Plus(sum) => Ok(Amount::Sum {
            terms: vec![
                pilot_amount_relative(cx, &sum.a, subject)?,
                pilot_amount_relative(cx, &sum.b, subject)?,
            ],
        }),
        ast::Amount::Minus(difference) => Ok(Amount::Difference {
            minuend: Box::new(pilot_amount_relative(cx, &difference.a, subject)?),
            subtrahend: Box::new(pilot_amount_relative(cx, &difference.b, subject)?),
        }),
        ast::Amount::Twice(twice) => Ok(Amount::Times {
            factor: 2.into(),
            of: Box::new(pilot_amount_relative(cx, &twice.of, subject)?),
        }),
        ast::Amount::Product(product) => {
            let factors: Vec<_> = product
                .factors
                .iter()
                .map(|factor| pilot_amount_relative(cx, factor, subject))
                .collect::<Result<_, _>>()?;
            crate::operands::fixed_product(factors)
        }
        ast::Amount::Devotion(devotion) => lower_devotion(devotion, cx.context),
        ast::Amount::CastCount(_)
        | ast::Amount::LifeChange(_)
        | ast::Amount::ManaSpent(_)
        | ast::Amount::PlayerActionCount(_) => {
            crate::operands::lower_history_amount(amount, "amount")
        }
        ast::Amount::CastManaValueSum(sum) => lower_other_casts_mana_value(sum, cx.context),
        ast::Amount::CounterCount(count) => {
            crate::operands::lower_counter_amount(count, |on| pilot_object(cx, on))
        }
        ast::Amount::DistinctCount(distinct) => pilot_distinct(cx, distinct, subject),
        ast::Amount::Count(count) => pilot_count(cx, &count.of, subject),
        ast::Amount::AttributeExtremum(extremum) => {
            let member = cx.vars.bind();
            crate::operands::lower_greatest(extremum, cx.context, member.id(), "amount", |filter| {
                pilot_measure_filter(cx, filter, subject)
            })
        }
        ast::Amount::Attribute(attribute) => {
            use ast::PropertyConstraintProperty as Property;
            let stat = match attribute.attribute {
                Property::Power => kir::Stat::Power,
                Property::Toughness => kir::Stat::Toughness,
                Property::ManaValue => kir::Stat::ManaValue,
                _ => return Err(operand("amount", "unsupported object measure")),
            };
            let object = measured_object(cx, &attribute.of)?;
            Ok(Amount::StatOf { object, stat })
        }
        // CR 102.2-102.3: "the number of opponents you have" counts the
        // live opponents as the step reads it.
        ast::Amount::OpponentCount(count) => match pilot_player(cx, &count.who)? {
            player if player.is_you() => Ok(Amount::CountPlayers {
                players: PlayerExpr::opponents_of(player),
            }),
            _ => Err(operand("amount", "opponent_count:not_you")),
        },
        // CR 608.2c: the counted group reads the same account row as
        // a direct instruction addressed to those players.
        ast::Amount::PlayerCount(count) => match count.of.as_ref() {
            ast::PlayerRef::Filtered(filtered)
                if card_result::player_result_read(filtered).is_some() =>
            {
                Ok(Amount::CountPlayers {
                    players: pilot_player(cx, &count.of)?,
                })
            }
            _ => crate::operands::lower_player_count(count, cx.context, cx.vars),
        },
        ast::Amount::LifeTotal(total) => Ok(Amount::LifeOf {
            player: pilot_player(cx, &total.of)?,
        }),
        // CR 107.1a: half of a number, rounded as printed.
        ast::Amount::Half(half) => {
            let round_up = match half.round {
                ast::AmountHalfRound::Up => true,
                ast::AmountHalfRound::Down => false,
                ast::AmountHalfRound::Exact => return Err(operand("amount", "half:exact")),
            };
            Ok(Amount::Half {
                of: Box::new(pilot_amount_relative(cx, &half.of, subject)?),
                round_up,
            })
        }
        _ => Err(operand("amount", variant(amount))),
    }
}

/// CR 105.2, 202.2, 608.2h: the number of colours one object has, or the
/// objects of a set have among them, read as the effect is applied ("for
/// each of that spell's colors", "for each color among permanents you
/// control"). One object is a set of one; a set is the one the same filter
/// would count. Other characteristics stay rejected here.
fn pilot_distinct(
    cx: &mut StepCx<'_>,
    distinct: &ast::AmountDistinctCount,
    subject: Option<&PlayerExpr>,
) -> Result<Amount, Failure> {
    use ast::AmountDistinctCountCharacteristic as C;
    let ast::AmountDistinctCount {
        characteristic,
        among,
    } = distinct;
    let characteristic = match characteristic {
        C::Color => kir::DistinctCharacteristic::Color,
        _ => return Err(operand("amount", "distinct_count:characteristic")),
    };
    let set = match among.as_ref() {
        ast::ObjectRef::It(_) | ast::ObjectRef::That(_) => SetExpr::One {
            object: pilot_object(cx, among)?,
        },
        ast::ObjectRef::Each(each) => match pilot_count(cx, &each.filter, subject)? {
            Amount::Count { set } => set,
            _ => return Err(operand("amount", "distinct_count:among")),
        },
        _ => return Err(operand("amount", "distinct_count:among")),
    };
    Ok(Amount::Distinct {
        set,
        characteristic,
    })
}

/// Whether a bound X's value itself reads the announced X.
fn contains_x(amount: &Amount) -> bool {
    match amount {
        Amount::Var {
            of: Ref::AnnouncedX,
        } => true,
        Amount::Times { of, .. } => contains_x(of),
        Amount::Sum { terms } => terms.iter().any(contains_x),
        Amount::Difference {
            minuend,
            subtrahend,
        } => contains_x(minuend) || contains_x(subtrahend),
        _ => false,
    }
}

/// CR 903.8: how many times the spell of the trigger's event has been cast
/// from the command zone this game.
fn event_spell_command_casts(
    cx: &mut StepCx<'_>,
    cast: &ast::AmountTimesCast,
) -> Result<Amount, Failure> {
    let object = super::activations::command_zone_cast_object(cast)
        .ok_or_else(|| operand("amount", "times_cast:scope"))?;
    match pilot_object(cx, object)? {
        Ref::EventObject {
            role: kir::EventObjectRole::CastSpell,
        } => Ok(kir::HistoryQuery::event_command_casts().amount()),
        _ => Err(operand("amount", "times_cast:object")),
    }
}

fn pilot_x_binding(
    cx: &mut StepCx<'_>,
    sentence: &ast::Sentence,
) -> Result<Option<Amount>, Failure> {
    let bindings = sentence.bindings.as_deref().unwrap_or_default();
    let original = match lower_x_binding(bindings, cx.context, cx.vars) {
        Ok(amount) => return Ok(amount),
        Err(failure) => failure,
    };
    // CR 608.2h, 903.8: the total of one object's casts does not change
    // while the effect applies, whichever instruction reads it.
    if let [binding] = bindings
        && let ast::Amount::TimesCast(cast) = &*binding.value
        && binding.as_of.is_none()
    {
        if cx.result_from.is_some() {
            return Err(operand("bindings", "linked_result_lifetime"));
        }
        return event_spell_command_casts(cx, cast).map(Some);
    }
    if !sentence.steps.iter().all(|step| {
        is_evaluated(step)
            || matches!(
                step,
                ast::Effect::Pump(_) | ast::Effect::Amass(_) | ast::Effect::GainAbilities(_)
            )
    }) {
        return Err(original);
    }
    let [binding] = bindings else {
        return Err(original);
    };
    if binding.as_of.is_some() {
        return Err(original);
    }
    if let ast::Amount::Count(count) = &*binding.value
        && let Some(zone) = &count.of.zone
        && matches!(zone.zone, ast::Zone::Graveyard | ast::Zone::Hand)
    {
        // Allocate a target on the first step before lowering the count,
        // preserving announcement order. The account identifies its slot.
        let who = match sentence.steps.first() {
            Some(ast::Effect::Draw(draw)) => Some(&draw.who),
            Some(ast::Effect::Mill(mill)) => Some(&mill.who),
            Some(ast::Effect::Variant99(life)) => Some(&life.who),
            _ => None,
        };
        if let Some(who) = who
            && matches!(
                who.as_ref(),
                ast::PlayerRef::TargetPlayer(_) | ast::PlayerRef::TargetOpponent(_)
            )
            && referent::zone_owner_names(&count.of, who)
        {
            pilot_player(cx, who)?;
        }
        let value = pilot_count(cx, &count.of, None)?;
        if cx.result_from.is_some() {
            return Err(operand("bindings", "linked_result_lifetime"));
        }
        return Ok(Some(value));
    }
    let target_count = cx.program.targets.len();
    // CR 404.2, 608.2h: a pump can bind X to the CDA's public set,
    // read once as the effect begins.
    let amount = if matches!(sentence.steps.as_slice(), [ast::Effect::Pump(_)])
        && matches!(&*binding.value, ast::Amount::DistinctCount(x)
            if x.characteristic == ast::AmountDistinctCountCharacteristic::CardType)
    {
        super::statics::cda_value(&binding.value)
            .ok()
            .filter(Amount::counts_graveyard_types)
    } else {
        pilot_amount(cx, &binding.value).ok()
    };
    let Some(amount) = amount else {
        return Err(original);
    };
    if cx.result_from.is_some() {
        return Err(operand("bindings", "linked_result_lifetime"));
    }
    if contains_x(&amount) || cx.program.targets.len() != target_count {
        return Err(original);
    }
    Ok(Some(amount))
}

/// CR 201.5a: the card's name inside a quoted ability names the grantor.
/// A resolving step's grant has none to read once its spell or ability has
/// resolved (CR 113.7a, 611.2c), so the name is refused there.
pub(crate) fn grantor_allowed() -> Result<(), Failure> {
    if crate::references::in_resolving_quote() {
        return Err(step("gain-abilities", "quoted:grantor"));
    }
    Ok(())
}

/// A step outside every verb module's rows: `verb:<effect>:<detail>`.
pub(crate) fn step(effect: &str, detail: &str) -> Failure {
    unsupported("effects.steps", format!("verb:{effect}:{detail}"))
}

pub(crate) fn append_spell_effects(
    program: &mut SpellProgram,
    effects: &[ast::Sentence],
    block: usize,
    slots: &mut BTreeMap<String, u32>,
    scope: impl Into<Scope>,
    context: Context,
    vars: &VarIds,
) -> Result<(), Failure> {
    let scope = scope.into();
    let event = scope.event;
    if effects.is_empty() {
        return Err(unsupported("abilities.effects", "empty spell effects"));
    }
    let source_block = source_block(block)?;
    // CR 701.20a, 701.20e: an inspection's id is held for the rest of the
    // block, whose readers fold into its body.
    let _inspections = vars.scope();
    let mut split = None;
    let mut sentences = effects.iter().peekable();
    // CR 115.1d, 601.2c: a leading declaration of a counted group ("Choose
    // two target creature cards in your graveyard") is announced by the one
    // later instruction that acts on "the chosen cards".
    let mut declared: Option<&ast::ObjectRef> = None;
    // CR 601.2c: a leading standalone declaration announces a target.
    // It contributes to the antecedent scope and emits no resolving instruction.
    if let Some(sentence) = sentences.peek()
        && let [action @ ast::Effect::DeclareTarget(declaration)] = sentence.steps.as_slice()
    {
        reads_only(action, &["what"])?;
        let reject = || step("declare-target", "mandatory_permanent");
        if context != Context::Spell
            || !program.targets.is_empty()
            || sentence.condition.is_some()
            || sentence.condition_kind.is_some()
            || !sentence.bindings.as_ref().is_none_or(Vec::is_empty)
        {
            return Err(reject());
        }
        let ast::AmountCounterCountOn::ObjectRef(object) = declaration.what.as_ref() else {
            return Err(reject());
        };
        if target_group::counted(object) {
            declared = Some(object);
        } else {
            bind_printed_target(
                program,
                slots,
                object,
                TargetRequirement::Permanent,
                &TargetReads::new(context, true),
            )?;
        }
        if program.has_optional_targets() {
            return Err(reject());
        }
        sentences.next();
    }
    while let Some(sentence) = sentences.next() {
        if sentence.condition.is_some() || sentence.condition_kind.is_some() {
            return Err(unsupported(
                "effects.condition",
                "unconsumed conditional instruction",
            ));
        }
        // CR 701.23a, 701.24a: a search whose reveal or move begins the next
        // sentence ("Search your library for .... Reveal those cards, put
        // them into your hand, then shuffle.") is one search run.
        let joined;
        let sentence = match (sentence.steps.as_slice(), sentences.peek()) {
            ([ast::Effect::Search(_)], Some(next))
                if sentence.bindings.as_ref().is_none_or(Vec::is_empty)
                    && next.condition.is_none()
                    && next.condition_kind.is_none()
                    && next.bindings.as_ref().is_none_or(Vec::is_empty)
                    && matches!(
                        next.steps.first(),
                        Some(ast::Effect::Reveal(_) | ast::Effect::MoveZone(_))
                    ) =>
            {
                let next = sentences.next().expect("peeked");
                let printed: Vec<&ast::Effect> = sentence.steps.iter().chain(&next.steps).collect();
                let mut copy = crate::references::Copied::new(ast::Sentence {
                    condition: None,
                    condition_kind: None,
                    condition_position: None,
                    bindings: None,
                    steps: printed.iter().map(|&step| step.clone()).collect(),
                    otherwise: None,
                    after_conditional: None,
                });
                for (index, step) in printed.into_iter().enumerate() {
                    copy.register(step, |joined| &joined.steps[index]);
                }
                joined = copy;
                &*joined
            }
            _ => sentence,
        };
        let chosen;
        let sentence = match declared {
            Some(object) if target_group::names_chosen(sentence) => {
                chosen = target_group::announce_chosen(sentence, object);
                declared = None;
                &chosen[0]
            }
            _ => sentence,
        };
        if sentence.steps.is_empty() {
            return Err(invalid("effects.steps", "empty instruction group"));
        }
        let x_readers: Vec<bool> = sentence.steps.iter().map(reads_x).collect();
        let bound = pilot_x_binding(
            &mut StepCx {
                program,
                slots,
                context,
                event,
                event_is_source: scope.event_is_source,
                spell_source: context == Context::Spell || scope.spell_source,
                floor: scope.floor,
                subject: None,
                source_block,
                x: None,
                x_consumed: false,
                result_from: None,
                captured_result: scope.captured_result,
                captured_event_object: scope.captured_event_object,
                captured_target: scope.captured_target,
                own_zone_source: scope.own_zone_source,
                vars,
                pick_player: None,
                choice: None,
            },
            sentence,
        );
        // CR 608.2c, 608.2h: an X that counts an earlier step's result
        // ("where X is the number of creatures destroyed this way") is
        // read by its one later step, which joins that step.
        let (bound, result_x) = match bound {
            Ok(bound) => (bound, None),
            Err(failure) => match (
                sentence.bindings.as_deref(),
                x_readers.iter().rposition(|r| *r),
            ) {
                (Some([binding]), Some(_)) if x_readers.iter().filter(|r| **r).count() == 1 => {
                    (None, Some((&*binding.value, failure)))
                }
                _ => return Err(failure),
            },
        };
        // CR 107.3a, 602.2b: a "Remove X counters" cost fixes X as it is paid.
        let fixed_x = bound.is_none() && result_x.is_none() && scope.counter_x;
        let bound = bound.or_else(|| {
            fixed_x.then_some(Amount::Var {
                of: Ref::CostResult {
                    role: kir::StepRole::Amount,
                },
            })
        });
        // CR 107.3f: an X only this sentence's optional payment prints is
        // the X its payer chooses, which the payment's `IfPays` binds.
        let bound = match bound {
            None if result_x.is_none() && x_readers.contains(&true) => {
                crate::references::bind_payment_x(sentence, || vars.bind().hold()).map(|id| {
                    Amount::Var {
                        of: Ref::BoundVar { id },
                    }
                })
            }
            bound => bound,
        };
        // CR 107.3, 118.12a: an X only the sentence's "unless pays {X}"
        // reads goes to that payment.
        if !fixed_x
            && let Some(x) = &bound
            && !(x_readers.iter().all(|reads| !reads)
                && crate::references::defer_x_to_payment(sentence, x))
        {
            stable_rereads(&sentence.steps, &x_readers, x)?;
        }
        let reads = |range| {
            (bound.is_some() || result_x.is_some())
                && x_readers
                    .get(range)
                    .is_some_and(|r: &[bool]| r.contains(&true))
        };
        let member_sequence = card_result::member_quantity_sequence(sentence);
        let mut members = None;
        let mut at = 0;
        while let Some(s) = sentence.steps.get(at) {
            let mut cx = StepCx {
                program: &mut *program,
                slots: &mut *slots,
                event,
                event_is_source: scope.event_is_source,
                spell_source: context == Context::Spell || scope.spell_source,
                floor: scope.floor,
                subject: None,
                context,
                source_block,
                x: None,
                x_consumed: false,
                result_from: None,
                captured_result: scope.captured_result,
                captured_event_object: scope.captured_event_object,
                captured_target: scope.captured_target,
                own_zone_source: scope.own_zone_source,
                vars,
                pick_player: None,
                choice: None,
            };
            if split.is_some() || matches!(s, ast::Effect::SeparatePiles(_)) {
                piles::lower(&mut cx, &mut split, s)?;
                at += 1;
                continue;
            }
            if let Some((range, subjects)) = &member_sequence
                && at == *range.start()
            {
                let players = pilot_player(&mut cx, subjects[0])?;
                let member = vars.bind();
                for who in subjects {
                    let path = crate::references::player_path(who)
                        .ok_or_else(|| operand("ref", "member_unplaced"))?;
                    member.name(&path);
                }
                members = Some((players, member, cx.program.instructions.len()));
            }
            // CR 701.23a, 701.24a: a search run spans its reveal, move and
            // shuffle steps. Only its count ("up to X ...") reads a bound X.
            if matches!(s, ast::Effect::Search(_)) {
                if reads(at..at + 1) {
                    if let Some((_, original)) = &result_x {
                        return Err(original.clone());
                    }
                    cx.x = bound.clone();
                }
                let (instructions, consumed) = library::search(&mut cx, &sentence.steps[at..])?;
                if (cx.x.is_some() && !cx.x_consumed) || reads(at + 1..at + consumed) {
                    return Err(unsupported("bindings", "unconsumed count binding"));
                }
                program.instructions.extend(instructions);
                at += consumed;
                continue;
            }
            // CR 705.1-705.2: a flip's printed outcomes lower inside the
            // coin's scope, each as its own sentences.
            if matches!(s, ast::Effect::FlipCoin(_)) {
                let last = at + 1 == sentence.steps.len() && sentences.peek().is_none();
                if reads(at..at + 1) {
                    return Err(unsupported("bindings", "unconsumed count binding"));
                }
                let instruction = coin::lower(&mut cx, s, last, |branch, slots, effects| {
                    append_spell_effects(branch, effects, block, slots, scope, context, vars)
                })?;
                program.instructions.push(instruction);
                crate::references::lowered(s, program.instructions.len() - 1);
                at += 1;
                continue;
            }
            // CR 701.38a: a vote encloses every later sentence of its
            // block, the readers of its tally.
            if matches!(s, ast::Effect::Vote(_)) {
                if at + 1 != sentence.steps.len() || reads(at..at + 1) {
                    return Err(step("vote", "following_steps"));
                }
                let rest = &effects[effects.len() - sentences.len()..];
                sentences.by_ref().for_each(drop);
                let instruction = vote::lower(&mut cx, s, rest, |branch, slots, effects| {
                    append_spell_effects(branch, effects, block, slots, scope, context, vars)
                })?;
                program.instructions.push(instruction);
                crate::references::lowered(s, program.instructions.len() - 1);
                at += 1;
                continue;
            }
            // CR 706.3a: a roll's result table lowers inside the die's
            // scope, each row as its own sentences.
            if matches!(s, ast::Effect::RollDice(roll) if roll.table.is_some()) {
                let last = at + 1 == sentence.steps.len() && sentences.peek().is_none();
                if reads(at..at + 1) {
                    return Err(unsupported("bindings", "unconsumed count binding"));
                }
                let instruction = random::table(&mut cx, s, last, |branch, slots, effects| {
                    append_spell_effects(branch, effects, block, slots, scope, context, vars)
                })?;
                program.instructions.push(instruction);
                crate::references::lowered(s, program.instructions.len() - 1);
                at += 1;
                continue;
            }
            if let ast::Effect::Amass(amass) = s {
                reads_only(s, &["subtype", "amount"])?;
                // CR 701.47a, 608.2h: the shared step reader, so "amass X,
                // where X is ..." reads the sentence's bound X once.
                if reads(at..at + 1) {
                    if let Some((_, original)) = &result_x {
                        return Err(original.clone());
                    }
                    cx.x = bound.clone();
                }
                let amount = pilot_amount(&mut cx, &amass.amount)?;
                if cx.x.is_some() && !cx.x_consumed {
                    return Err(unsupported("bindings", "unconsumed count binding"));
                }
                let subtype = kir::CreatureType::from_name(&amass.subtype)
                    .ok_or_else(|| step("amass", "creature-subtype"))?;
                let player = PlayerExpr::you(context);
                let armies = kir::SetExpr::Matching {
                    zone: kir::ZoneExpr::Battlefield,
                    filter: kir::Pred(vec![
                        kir::Atom::Type {
                            kind: CardKind::Creature,
                        },
                        kir::Atom::Subtype {
                            subtype: "Army".into(),
                        },
                        kir::Atom::ControlledBy {
                            player: player.clone(),
                        },
                    ]),
                };
                // CR 701.47a: creation, choice, counters and the additive
                // type change occur during one resolution.
                let army = vars.bind();
                let chosen = kir::SetExpr::Pool {
                    pool: kir::Ref::BoundVar { id: army.id() },
                };
                program.instructions.extend([
                    Instruction::Kernel {
                        source_block,
                        node: kir::Node::If {
                            condition: kir::Cond::Not {
                                condition: Box::new(kir::Cond::Exists {
                                    set: armies.clone(),
                                }),
                            },
                            then: Box::new(kir::Node::Do(Verb::CreateTokens {
                                controller: player,
                                parts: vec![kir::TokenPart {
                                    count: Amount::fixed(1),
                                    token: kir::TokenSpec::Recipe(TokenRecipe::creature(
                                        vec![Color::B],
                                        vec![subtype.name().into(), "Army".into()],
                                        0.into(),
                                        0.into(),
                                    )),
                                }],
                                tapped: false,
                                attacking: None,
                            })),
                            otherwise: None,
                        },
                    },
                    Instruction::Kernel {
                        source_block,
                        node: kir::Node::Choose {
                            var: army.id(),
                            chooser: kir::ChoiceBy::decision(PlayerExpr::you(context)),
                            domain: kir::ChoiceDomain::Objects {
                                set: armies,
                                minimum: Amount::fixed(1),
                                maximum: Amount::fixed(1),
                            },
                            body: Box::new(kir::Node::Seq(vec![
                                kir::Node::Do(Verb::put_counters(
                                    chosen.clone(),
                                    kir::CounterKind::PlusOnePlusOne,
                                    amount,
                                )),
                                kir::Node::Do(continuous::effect(
                                    chosen,
                                    vec![kir::Change::Subtypes {
                                        op: kir::ChangeOp::Add,
                                        family: kir::SubtypeFamily::Creature,
                                        subtypes: vec![subtype.name().into()],
                                    }],
                                    kir::Until::Indefinite,
                                )),
                            ])),
                        },
                    },
                ]);
                at += 1;
                continue;
            }
            // CR 608.2c-d: a choice among a library prefix's inspected cards,
            // which the block's inspection fold gives its readers.
            if !reads(at..at + 1)
                && let Some(instructions) = selection::lower(&mut cx, s)?
            {
                program.instructions.extend(instructions);
                at += 1;
                continue;
            }
            // A group step that reads a bound X stays on the single-target
            // path, which rejects the counted occurrence: one printed count
            // is never re-evaluated per member (CR 608.2h). "Up to X target"
            // reads it once, as its computed count (CR 601.2c).
            let computed =
                reads(at..at + 1) && result_x.is_none() && target_group::computed_count(s);
            if computed {
                cx.x = bound.clone();
            }
            if (!reads(at..at + 1) || computed)
                && let Some(instructions) = target_group::lower(&mut cx, s)?
            {
                if cx.x.is_some() && !cx.x_consumed {
                    return Err(unsupported("bindings", "unconsumed count binding"));
                }
                let one = instructions.len() == 1;
                program.instructions.extend(instructions);
                if one {
                    crate::references::lowered(s, program.instructions.len() - 1);
                }
                at += 1;
                continue;
            }
            // CR 701.35a: one announced permanent detained by two rule
            // changes on its one slot.
            if !reads(at..at + 1)
                && let ast::Effect::Detain(detain) = s
            {
                reads_only(s, &["what"])?;
                let instructions = combat::detain(&mut cx, &detain.what)?;
                program.instructions.extend(instructions);
                at += 1;
                continue;
            }
            if reads(at..at + 1) {
                cx.x = match &result_x {
                    Some((value, original)) => {
                        // Deferring only admits a binding that joins a result.
                        let targets = cx.program.targets.len();
                        match pilot_amount(&mut cx, value) {
                            Ok(amount)
                                if cx.result_from.is_some()
                                    && !contains_x(&amount)
                                    && cx.program.targets.len() == targets =>
                            {
                                Some(amount)
                            }
                            _ => return Err(original.clone()),
                        }
                    }
                    None => bound.clone(),
                };
            }
            if let ast::Effect::SetPt(setter) = s
                && let Some(next @ ast::Effect::ModifyCharacteristics(modify)) =
                    sentence.steps.get(at + 1)
                && next
                    .first_unread_field(&["what", "modifiers", "snapshot", "duration"])
                    .is_none()
                && let Some(duration) = modify.duration.as_deref()
                && continuous::all_types_with_setter(
                    setter,
                    &modify.what,
                    &modify.modifiers,
                    duration,
                )
            {
                let instruction = continuous::set_pt(&mut cx, setter, true)?;
                if cx.x.is_some() && !cx.x_consumed {
                    return Err(unsupported("bindings", "unconsumed count binding"));
                }
                program.instructions.push(instruction);
                at += 2;
                continue;
            }
            // CR 701.20a, 401.4, 608.2c: a reveal "until" and the words after
            // it, in its sentence and the next ones, that move its cards.
            if !reads(at..sentence.steps.len())
                && let Some(put) = reveal::until_put(
                    &mut cx,
                    s,
                    &sentence.steps[at + 1..],
                    &sentences.clone().collect::<Vec<_>>(),
                )
            {
                let (instruction, taken) = put?;
                program.instructions.push(instruction);
                sentences.by_ref().take(taken).for_each(drop);
                at = sentence.steps.len();
                continue;
            }
            // CR 701.20a, 608.2c: a one-card reveal ending the sentence and
            // the next sentence's put of that card if it matches.
            if at + 1 == sentence.steps.len()
                && !reads(at..at + 1)
                && let Some(next) = sentences.peek().copied()
                && let Some(instruction) = reveal::top_card_put(&mut cx, s, next)
            {
                program.instructions.push(instruction?);
                sentences.next();
                at += 1;
                continue;
            }
            // CR 608.2c-d, 706.2: a resolution choice ("choose a <type>", a
            // roll without a table, a random pick, a kept set) and the one step that
            // reads what it binds. Every other chosen value rejects in the
            // step table.
            let choice = match s {
                ast::Effect::CreatureType(choice) => {
                    reads_only(s, &["category", "who"])?;
                    Some((
                        "choose-value",
                        &choice.who,
                        kir::ChoiceDomain::Value {
                            kind: kir::ValueDomain::CreatureType,
                        },
                        crate::operands::Chosen::Type,
                    ))
                }
                // CR 205.2a: a card type; CR 110.4: "permanent type" offers
                // only the types a permanent can have.
                ast::Effect::CardType(choice) => {
                    reads_only(s, &["category", "who", "within"])?;
                    Some((
                        "choose-value",
                        &choice.who,
                        kir::ChoiceDomain::Value {
                            kind: kir::ValueDomain::CardType {
                                among: if choice.within.is_some() {
                                    kir::CardTypeName::PERMANENT.to_vec()
                                } else {
                                    kir::CardTypeName::ALL.to_vec()
                                },
                            },
                        },
                        crate::operands::Chosen::Type,
                    ))
                }
                // CR 105.4, 608.2d: one colour, named as the effect is applied.
                ast::Effect::Color(choice) => {
                    reads_only(s, &["category", "who"])?;
                    Some((
                        "choose-value",
                        &choice.who,
                        kir::ChoiceDomain::Value {
                            kind: kir::ValueDomain::Colors {
                                minimum: 1,
                                maximum: 1,
                            },
                        },
                        crate::operands::Chosen::Color,
                    ))
                }
                _ => None,
            };
            let choice = match choice {
                Some((verb, who, domain, chosen)) => {
                    if !matches!(**who, ast::PlayerRef::You(_)) {
                        return Err(step(verb, "unlowered"));
                    }
                    Some((
                        verb,
                        kir::ChoiceBy::decision(PlayerExpr::you(context)),
                        domain,
                        chosen,
                    ))
                }
                None => match s {
                    ast::Effect::RollDice(_) => {
                        let (player, sides) = random::die(&mut cx, s, false)?;
                        Some((
                            "roll-dice",
                            kir::ChoiceBy::Random { player },
                            kir::ChoiceDomain::Value {
                                kind: kir::ValueDomain::Die {
                                    sides,
                                    modifier: None,
                                },
                            },
                            crate::operands::Chosen::Die,
                        ))
                    }
                    ast::Effect::ChooseRandom(_) => {
                        let (player, domain, pool) = random::pick(&mut cx, s)?;
                        Some((
                            "choose-random",
                            kir::ChoiceBy::Random { player },
                            domain,
                            crate::operands::Chosen::Pool(pool),
                        ))
                    }
                    // CR 101.4: a kept set chosen for each player, read by
                    // "sacrifice the rest".
                    ast::Effect::ChooseObject(_) => {
                        choose_object::keep(&mut cx, s)?.map(|(chooser, domain, pool)| {
                            (
                                "choose-object",
                                chooser,
                                domain,
                                crate::operands::Chosen::Pool(pool),
                            )
                        })
                    }
                    _ => None,
                },
            };
            // A peeled "may" encloses the choice and its "if you do" reader,
            // which arrives here as the choice's next step.
            if let Some((verb, chooser, domain, chosen)) = choice {
                // A choice ending its sentence reads into every step of the
                // next one ("get +1/+0 and gain indestructible").
                let following = if at + 1 == sentence.steps.len() {
                    sentences.peek().copied().filter(|next| {
                        next.condition.is_none()
                            && next.condition_kind.is_none()
                            && next.bindings.as_ref().is_none_or(Vec::is_empty)
                            && !next.steps.is_empty()
                    })
                } else {
                    None
                };
                let readers = match sentence.steps.get(at + 1) {
                    Some(next) => std::slice::from_ref(next),
                    None => match following {
                        Some(next) => next.steps.as_slice(),
                        None => return Err(step(verb, "unlowered")),
                    },
                };
                if reads(at..at + 2) {
                    return Err(step(verb, "unlowered"));
                }
                // CR 608.2c-d: what the choice binds is in scope while the
                // steps that read it are lowered.
                let bound = vars.bind();
                let var = bound.id();
                let scope = crate::operands::bind_chosen(var, chosen);
                let mut body = Vec::with_capacity(readers.len());
                for next in readers {
                    let Instruction::Kernel { node, .. } = lower_step(&mut cx, next)?;
                    body.push(node);
                }
                if !scope.read() || cx.result_from.is_some() {
                    return Err(step(verb, "unlowered"));
                }
                drop(scope);
                let body = match <[kir::Node; 1]>::try_from(body) {
                    Ok([node]) => node,
                    Err(members) => kir::Node::Seq(members),
                };
                program.instructions.push(Instruction::Kernel {
                    node: kir::Node::Choose {
                        var,
                        chooser,
                        domain,
                        body: Box::new(body),
                    },
                    source_block,
                });
                if following.is_some() {
                    sentences.next();
                }
                at += 2;
                continue;
            }
            // CR 614.15: an alternative lowers as though its original never
            // happened, since only one of them does; the original's own
            // instruction then precedes it again.
            let original = set_aside_original(&mut cx, s);
            let instruction = lower_step(&mut cx, s);
            cx.program.instructions.extend(original);
            let instruction = instruction?;
            if cx.x.is_some() && !cx.x_consumed {
                return Err(unsupported("bindings", "unconsumed count binding"));
            }
            let result_from = cx.result_from;
            if let Some(from) = result_from
                && matches!(s, ast::Effect::ModifyCharacteristics(m) if m.stated_as.is_some())
            {
                continuous::on_entry(program, from, instruction, context)?;
            } else if let Some(from) = result_from {
                card_result::join_instructions(program, from, instruction);
                crate::references::joined(from);
                if let Some(Instruction::Kernel {
                    node: kir::Node::Seq(nodes),
                    ..
                }) = program.instructions.get(from)
                {
                    crate::references::joined_reader(s, from, nodes.len() - 1);
                }
            } else {
                program.instructions.push(instruction);
                crate::references::lowered(s, program.instructions.len() - 1);
            }
            if let Some((range, _)) = &member_sequence
                && at == *range.end()
            {
                let (players, member, start) = members.take().expect("started member sequence");
                if program.instructions.len() != start + 1 || result_from != Some(start) {
                    return Err(operand("amount", "quantity_member_scope"));
                }
                let Some(Instruction::Kernel {
                    node: node @ kir::Node::Seq(_),
                    source_block,
                }) = program.instructions.pop()
                else {
                    return Err(operand("amount", "quantity_member_scope"));
                };
                program.instructions.push(Instruction::Kernel {
                    node: kir::Node::ForEach {
                        var: member.id(),
                        over: kir::Domain::Players { players },
                        body: Box::new(node),
                    },
                    source_block,
                });
            }
            at += 1;
        }
    }
    if split.is_some() {
        return Err(step("separate-piles", "missing_disposition"));
    }
    // A declaration no instruction announced (a measured prefix) leaves its
    // slots unbound; the target proof then rejects the block (CR 601.2c).
    Ok(())
}

/// The original's own instruction, set aside while its printed "instead"
/// alternative `step` lowers (CR 614.15): the last instruction, when the
/// account placed `step` as an alternative and its original there.
fn set_aside_original(cx: &mut StepCx<'_>, step: &ast::Effect) -> Option<Instruction> {
    let path = crate::references::step_path(step)?;
    let original = format!("{}/original", path.strip_suffix("/instead/0")?);
    let at = crate::references::instruction_of(&original)?;
    if at + 1 != cx.program.instructions.len() {
        return None;
    }
    cx.program.instructions.pop()
}

/// CR 608.2c-d: scope each resolution choice to its own action. If
/// the action lowered its own "may", choose only after accepting it.
fn lower_step(cx: &mut StepCx<'_>, s: &ast::Effect) -> Result<Instruction, Failure> {
    let scope = cx.vars.scope();
    let outer = cx.choice.take();
    let instruction = lower_action(cx, s);
    let Some((var, chooser, domain)) = std::mem::replace(&mut cx.choice, outer) else {
        // Inspections intentionally hold their bindings for later steps.
        scope.hold();
        return instruction;
    };
    let Instruction::Kernel { node, source_block } = instruction?;
    let choose = |body| kir::Node::Choose {
        var,
        chooser: kir::ChoiceBy::decision(chooser),
        domain,
        body,
    };
    let node = match node {
        kir::Node::Optional {
            chooser,
            up_to,
            node,
        } => kir::Node::Optional {
            chooser,
            up_to,
            node: Box::new(choose(node)),
        },
        node => choose(Box::new(node)),
    };
    Ok(Instruction::Kernel { source_block, node })
}

/// The dispatch table: one row per AST effect, with no default row. A row
/// reads its listed fields and rejects a step printing any other at that
/// field; an effect without a verb module rejects under its own name.
fn lower_action(cx: &mut StepCx<'_>, s: &ast::Effect) -> Result<Instruction, Failure> {
    // CR 115.1, 601.2c, 608.2d: a peeled optional's target chooser is
    // announced through the step's own target path before its body reads
    // it; the optional wrap then names that slot as the chooser.
    if let Some((chooser, copy)) = compose::control::announced_decider(s) {
        pilot_player(cx, chooser)?;
        let copy = crate::references::copied(s, copy);
        return lower_step(cx, &copy);
    }
    // CR 608.2c, 608.2h: an operand that names the member of the
    // instruction's player group reads each member in turn.
    if let Some((group, path)) = for_each::named_member(cx, s) {
        let players = pilot_player(cx, group)?;
        return for_each::member_loop(cx, &path, players, |cx, _| lower_step(cx, s));
    }
    use ast::Effect as E;
    let name = s.tag();
    match s {
        E::CreateDelayedTrigger(e) => {
            reads_only(
                s,
                &[
                    "trigger",
                    "effects",
                    "occurrence",
                    "nextOnly",
                    "targets",
                    "duration",
                ],
            )?;
            let watched_target = match (e.duration.as_deref(), e.trigger.as_ref()) {
                (Some(ast::Duration::ThisTurn(_)), ast::Trigger::Dies(death))
                    if e.trigger.first_unread_field(&["what"]).is_none() =>
                {
                    match referent::permanent(cx, &death.what)? {
                        Ref::Target { slot } => Some(slot),
                        _ => None,
                    }
                }
                _ => None,
            };
            compose::resolution_triggers::delayed(
                e,
                cx.context,
                cx.source_block,
                cx.program,
                watched_target,
                cx.event,
            )
        }
        // CR 603.12: the body of the payment it reads, or a reader of the
        // action printed just before it (`compose::control::peel`).
        E::CreateReflexiveTrigger(e) => {
            reads_only(s, &["event", "effects"])?;
            compose::resolution_triggers::reflexive(cx, e)
        }
        // CR 701.20a-b, 701.20e: a look or a reveal; a reorder of the
        // looked-at prefix is consumed with its put by the block loop.
        E::LookAt(_) => look::inspect(cx, s),
        E::Variant27(_) => manifest::lower(cx, s),
        E::ManifestDread(_) => manifest::dread(cx, s),
        E::Reveal(_) => reveal::inspect(cx, s),
        // CR 608.2d: a choice among the cards of an inspected hand.
        E::ChooseObject(_) => choose_object::lower(cx, s),
        E::GainControl(e) => {
            reads_only(s, &["who", "what", "duration"])?;
            continuous::control(cx, &e.who, &e.what, e.duration.as_deref())
        }
        E::LoseAbilities(e) => {
            reads_only(s, &["what", "removal", "duration"])?;
            continuous::lose_abilities(cx, &e.what, &e.removal, e.duration.as_deref())
        }
        E::CantHaveAbilities(e) => {
            reads_only(s, &["what", "abilities", "duration"])?;
            continuous::forbid_abilities(cx, &e.what, &e.abilities, e.duration.as_deref())
        }
        E::Become(e) => {
            reads_only(s, &["what", "spec", "duration"])?;
            continuous::lower_become(cx, &e.what, &e.spec, e.duration.as_deref())
        }
        E::ModifyCharacteristics(e) => {
            reads_only(
                s,
                &["what", "modifiers", "snapshot", "statedAs", "duration"],
            )?;
            let ast::LitEffectCreated::EffectCreated = e.snapshot;
            continuous::modify(
                cx,
                &e.what,
                &e.modifiers,
                e.stated_as,
                e.duration.as_deref(),
            )
        }
        // CR 701.35a: detain is two instructions; the block lowers it
        // through `lower_detain`, so a nested detain is not admitted.
        E::Detain(_) => Err(step(name, "nested")),
        E::Cant(e) => {
            reads_only(s, &["what", "action", "duration"])?;
            combat::lower(cx, &e.what, &e.action, required(name, &e.duration)?)
        }
        E::CombatRule(e) => {
            reads_only(s, &["what", "rule", "duration"])?;
            combat::lower_rule(cx, &e.what, &e.rule, required(name, &e.duration)?)
        }
        E::PlayerRule(e) => {
            reads_only(s, &["rule", "duration"])?;
            install::player_rule(cx, &e.duration, install::PlayerRule::Rule(&e.rule))
        }
        E::PlayerGainAbilities(e) => {
            reads_only(s, &["who", "abilities", "duration"])?;
            install::player_rule(cx, &e.duration, install::PlayerRule::Grant(e))
        }
        E::Prohibit(e) => {
            reads_only(s, &["prohibition", "duration"])?;
            install::prohibit(cx, e)
        }
        E::GrantCastKeyword(e) => {
            reads_only(
                s,
                &["duration", "timing", "caster", "from", "what", "keyword"],
            )?;
            install::grant_cast_keyword(cx, e)
        }
        E::ModifySpellsCast(e) => {
            reads_only(s, &["duration", "scope", "modifiers"])?;
            install::modify_spells_cast(cx, e)
        }
        E::UntapStepSuppression(e) => {
            reads_only(s, &["what", "step", "duration"])?;
            install::untap_skip(cx, e)
        }
        E::Choice(e) => {
            reads_only(s, &["who", "options"])?;
            instruction_choice(cx, e)
        }
        E::Variant105(e) => {
            if e.who.is_some() && e.effect == ast::EffectVariant105Effect::Untap {
                reads_only(s, &["what", "who"])?;
                return tap::attacking_opponent_untap(cx, e);
            }
            reads_only(s, &["what"])?;
            match e.effect {
                ast::EffectVariant105Effect::Untap => tap::untap(cx, &e.what),
                ast::EffectVariant105Effect::Tap => tap::tap(cx, &e.what),
            }
        }
        E::Variant25(e) => match e.effect {
            ast::EffectVariant25Effect::Transform => {
                reads_only(s, &["what", "who", "optional"])?;
                let who = e.who.as_deref().ok_or_else(|| step(name, "who"))?;
                transform::lower(cx, &e.what, who, e.optional.is_some())
            }
            ast::EffectVariant25Effect::Convert => Err(unlowered(s)),
        },
        // CR 610.4: "phases out until ..." and phasing in stay refused.
        E::Variant37(e) => match e.effect {
            ast::EffectVariant37Effect::PhaseOut => {
                reads_only(s, &["what"])?;
                phasing::phase_out(cx, &e.what)
            }
            ast::EffectVariant37Effect::PhaseIn => Err(unlowered(s)),
        },
        E::Destroy(e) => {
            reads_only(s, &["what", "optional", "regenerationForbidden"])?;
            destroy::lower(
                cx,
                &e.what,
                e.optional.is_some(),
                e.regeneration_forbidden.is_some(),
            )
        }
        E::CreateToken(e) => {
            reads_only(s, &["who", "count", "token", "forEach"])?;
            tokens::lower(
                cx,
                e.who.as_deref(),
                &e.count,
                &e.token,
                e.for_each.as_deref(),
            )
        }
        E::ForEach(e) => {
            reads_only(s, &["each", "effects", "processing"])?;
            for_each::lower(cx, &e.each, &e.effects)
        }
        E::Goad(e) => {
            reads_only(s, &["what"])?;
            let on = if is_set(&e.what) {
                pilot_board_set(cx, &e.what, None)?
            } else {
                printed_set(cx, &e.what, TargetRequirement::Permanent)?
            };
            Ok(cx.act(Verb::DesignateObjects {
                on,
                designation: kir::ObjectDesignation::Goaded,
            }))
        }
        E::Variant76(e) if e.effect == ast::EffectVariant76Effect::Monstrosity => {
            reads_only(s, &["amount"])?;
            keyword_actions::monstrosity(cx, &e.amount)
        }
        E::Explore(e) => {
            reads_only(s, &["what", "times"])?;
            keyword_actions::explore(cx, &e.what, e.times.as_deref())
        }
        E::Connive(e) => {
            reads_only(s, &["what", "amount"])?;
            keyword_actions::connive(cx, &e.what, e.amount.as_deref())
        }
        E::Variant76(e) if e.effect == ast::EffectVariant76Effect::Support => {
            reads_only(s, &["amount"])?;
            keyword_actions::support(cx, &e.amount)
        }
        E::Variant76(e) if e.effect == ast::EffectVariant76Effect::Bolster => {
            reads_only(s, &["amount"])?;
            keyword_actions::bolster(cx, &e.amount)
        }
        E::Variant52(e) => {
            reads_only(s, &["action", "who", "times"])?;
            keyword_actions::lower(cx, e.action.as_str(), &e.who, e.times.as_deref(), |cx| {
                keyword_actions::once(cx, e.action)
            })
        }
        E::TimeTravel(e) => {
            reads_only(s, &["who", "times"])?;
            keyword_actions::lower(
                cx,
                "time-travel",
                &e.who,
                e.times.as_deref(),
                keyword_actions::time_travel,
            )
        }
        E::Attach(e) => {
            reads_only(s, &["who", "what", "to"])?;
            attach::lower(cx, e)
        }
        E::Fight(e) => {
            reads_only(s, &["a", "b"])?;
            keyword_actions::fight(cx, &e.a, &e.b)
        }
        E::GetCounters(e) => {
            reads_only(s, &["who", "counter", "count", "forEach"])?;
            counters::player(cx, e)
        }
        E::DoubleCounters(e) => {
            reads_only(s, &["counter", "on"])?;
            counters::double(cx, e)
        }
        E::MoveCounters(e) => {
            reads_only(s, &["counter", "count", "from", "to", "split"])?;
            counters::transfer(cx, e)
        }
        E::RemoveCounters(e) => {
            reads_only(s, &["from", "counter", "count"])?;
            counters::remove(cx, &e.from, &e.counter, &e.count)
        }
        E::Pump(e) => {
            reads_only(s, &["what", "power", "toughness", "duration", "forEach"])?;
            let duration = required(name, &e.duration)?;
            pump::lower(
                cx,
                &e.what,
                &e.power,
                &e.toughness,
                duration,
                e.for_each.as_deref(),
            )
        }
        E::MultiplyPt(e) => {
            reads_only(s, &["what", "stat", "factor", "times", "duration"])?;
            pump::multiply(cx, e)
        }
        E::SwitchPt(e) => {
            reads_only(s, &["what", "duration"])?;
            pump::switch(cx, &e.what, required(name, &e.duration)?)
        }
        E::Draw(draw) => draw::lower(cx, draw),
        E::Mill(action) => mill::lower(cx, action),
        E::Discard(action) => discard::lower(cx, action),
        E::Variant99(life) => life::lower(cx, life),
        E::Variant104(result) => game_result::lower(cx, result),
        E::GetEmblem(e) => {
            reads_only(s, &["who", "abilities"])?;
            emblem::lower(cx, e)
        }
        E::AddPhases(phases) => add_phases::lower(cx, phases),
        E::Sacrifice(action) => sacrifice::lower(cx, action),
        E::Damage(action) => damage::lower(cx, action),
        E::SelfReplacement(action) => damage::replacement(cx, action),
        E::PutCounters(action) => counters::lower(cx, action),
        E::DistributeCounters(action) => counters::distribute(cx, action),
        E::Exile(action) => exile::lower(cx, action),
        E::ReturnToHand(action) => return_to_hand::lower(cx, action),
        E::MoveZone(action) => move_zone::lower(cx, action),
        E::SetPt(action) => continuous::set_pt(cx, action, false),
        E::ExileUntil(e) => exile::lower_until(cx, e),
        E::Discover(e) => exile::discover(cx, e),
        E::Variant53(e) => {
            reads_only(s, &["who"])?;
            if e.effect == ast::EffectVariant53Effect::RingTempts
                && matches!(e.who.as_ref(), ast::PlayerRef::You(_))
            {
                return Ok(emblem::tempt(cx));
            }
            if e.effect != ast::EffectVariant53Effect::BecomeMonarch
                || !matches!(&*e.who, ast::PlayerRef::You(_))
            {
                return Err(step(name, "designation_holder"));
            }
            Ok(cx.act(Verb::SetDesignation {
                designation: kir::PlayerDesignation::Monarch,
                holder: PlayerExpr::you(cx.context),
            }))
        }
        E::CreateReplacement(e) => play_card::lower_move_exile(cx, e),
        E::GrantPlayPermission(e) => play_permission::lower(cx, e),
        E::PlayCard(e) => play_card::lower(cx, e),
        E::AdditionalLandPlays(e) => {
            reads_only(s, &["allowance", "duration"])?;
            continuous::land_plays(cx, &e.allowance, &e.duration)
        }
        E::Simultaneous(e) => {
            reads_only(s, &["steps"])?;
            simultaneous::lower(cx, &e.steps)
        }
        E::ShuffleIntoLibrary(e) => {
            reads_only(s, &["who", "what", "library"])?;
            library::shuffle_into(cx, &e.who, &e.what, &e.library)
        }
        E::Variant111(e) => {
            reads_only(s, &["amount"])?;
            let surveil = e.effect == ast::EffectVariant111Effect::Surveil;
            library::look(cx, &e.amount, surveil)
        }
        E::AddMana(e) => {
            let mana_child = cx.event.supplies_object(kir::EventObjectRole::ManaProducer);
            let mut bound_production = None;
            let player = if mana_child {
                match &*e.mana {
                    ast::ManaProduction::What(what)
                        if what.mana == ast::ManaProductionWhatMana::Produced =>
                    {
                        // CR 106.1b, 106.12a: the account must name the
                        // producer of this event, whose settled types are read.
                        if fixed_count(&what.amount) != Some(1)
                            || what.color_only
                            || !matches!(
                                referent::resolve(cx, &what.what),
                                Ok(Ref::EventObject {
                                    role: kir::EventObjectRole::ManaProducer
                                })
                            )
                        {
                            return Err(unsupported(
                                "mana",
                                "verb:add-mana:unproved-production-types",
                            ));
                        }
                        bound_production = Some(ManaProduction::EventProducedType {});
                    }
                    ast::ManaProduction::ChosenColor(_) => {
                        return Err(unsupported("mana", "verb:add-mana:unproved-entry-color"));
                    }
                    ast::ManaProduction::TriggerEventColor(_) => {
                        // The parent settles a bundle, not a color choice.
                        // Another immediate child's chosen color is not a
                        // member of this trigger's frozen event (CR 605.4a).
                        return Err(unsupported(
                            "mana",
                            "trigger:mana-production:dependent-choice",
                        ));
                    }
                    _ => {}
                }
                match e.who.as_ref() {
                    ast::PlayerRef::You(_) => PlayerExpr::you(cx.context),
                    // CR 603.2, 608.2h: the controller named by the account's
                    // event object is the one recorded when it produced mana.
                    ast::PlayerRef::Controller(controller)
                        if matches!(
                            referent::resolve(cx, &controller.of)?,
                            Ref::EventObject {
                                role: kir::EventObjectRole::ManaProducer
                            }
                        ) =>
                    {
                        PlayerExpr::event(kir::EventPlayerRole::ControllerOfEventObject)
                    }
                    _ => referent::player(cx, &e.who)?
                        .ok_or_else(|| operand("player", "unresolved"))?,
                }
            } else if matches!(&*e.who, ast::PlayerRef::You(_)) {
                PlayerExpr::you(cx.context)
            } else {
                return Err(unsupported("mana", "unsupported mana recipient"));
            };
            let (production, spend_restriction, kept_until_end_of_turn) =
                super::activations::lower_mana_output(
                    s,
                    e,
                    cx.context,
                    None,
                    bound_production,
                    None,
                )?;
            Ok(cx.act(Verb::AddMana {
                player,
                production,
                spend_restriction,
                kept_until_end_of_turn,
            }))
        }
        // A search run is lowered from its first step by the sentence loop.
        E::Search(_) => Err(step(name, "run")),
        E::Shuffle(e) => {
            reads_only(s, &["who", "library", "optional"])?;
            library::shuffle(cx, &e.who, &e.library, e.optional.is_some())
        }
        E::GainAbilities(e) => {
            reads_only(s, &["what", "abilities", "duration"])?;
            gain_abilities::lower(cx, &e.what, &e.abilities, e.duration.as_deref())
        }
        E::Regenerate(e) => {
            reads_only(s, &["what"])?;
            regenerate::lower(cx, &e.what)
        }
        E::PreventDamage(e) => {
            reads_only(s, &["prevention", "duration"])?;
            prevention::lower(cx, &e.prevention, required(name, &e.duration)?)
        }
        E::CopyStackObject(e) => {
            reads_only(
                s,
                &["what", "who", "count", "retarget", "optional", "decidedBy"],
            )?;
            copy_spell::lower(cx, e)
        }
        E::CopyCard(e) => {
            reads_only(s, &["what", "who", "count"])?;
            copy_card::lower(cx, e)
        }
        E::ChooseNewTargets(e) => {
            reads_only(s, &["what", "who", "timing", "optional"])?;
            retarget::choose_new(cx, e)
        }
        E::ChangeTargets(e) => {
            reads_only(s, &["what", "who", "scope"])?;
            retarget::change_all(cx, e)
        }
        E::Counter(e) => {
            reads_only(s, &["what"])?;
            counter::lower(cx, &e.what)
        }
        E::SkipTime(_)
        | E::AddTurns(_)
        | E::AddSteps(_)
        | E::Variant4(_)
        | E::RollDice(_)
        | E::RollAgain(_)
        | E::FlipCoin(_)
        | E::ChooseRandom(_)
        | E::LoseCounters(_)
        | E::DeclareTarget(_)
        | E::ChooseFriendOrFoe(_)
        | E::Color(_)
        | E::CardType(_)
        | E::CreatureType(_)
        | E::Variant20(_)
        | E::Number(_)
        | E::Parity(_)
        | E::CardName(_)
        | E::Type(_)
        | E::Flip(_)
        | E::TurnFace(_)
        | E::Variant31(_)
        | E::Variant32(_)
        | E::BecomeStatus(_)
        | E::SetDayNight(_)
        | E::Unattach(_)
        | E::OptionalGroup(_)
        | E::RepeatProcess(_)
        | E::VillainousChoice(_)
        | E::PayCost(_)
        | E::GrantLookPermission(_)
        | E::AssembleContraption(_)
        | E::ChaosEnsues(_)
        | E::Behold(_)
        | E::CollectEvidence(_)
        | E::Venture(_)
        | E::Incubate(_)
        | E::Earthbend(_)
        | E::Airbend(_)
        | E::UnlockDoor(_)
        | E::LockOrUnlockDoor(_)
        | E::Endure(_)
        | E::EmpowerJace(_)
        | E::Clash(_)
        | E::Vote(_)
        | E::SecretChoiceDamage(_)
        | E::CreateRole(_)
        | E::Recruit(_)
        | E::Blight(_)
        | E::Amass(_)
        | E::Variant76(_)
        | E::ShufflePile(_)
        | E::SeparatePiles(_)
        | E::ChoosePile(_)
        | E::LoseUnspentMana(_)
        | E::SetLifeTotal(_)
        | E::DoubleLifeTotal(_)
        | E::DoubleManaPool(_)
        | E::RemoveFromCombat(_)
        | E::Fateseal(_)
        | E::PutSticker(_)
        | E::PutCountersOf(_)
        | E::ExchangeControl(_)
        | E::ExchangeLifeTotals(_)
        | E::ExchangeValues(_)
        | E::ExchangeZones(_)
        | E::ScanLibrary(_)
        | E::LookTopMayRevealForMana(_)
        | E::FightEachOther(_)
        | E::Modal(_)
        | E::ChangeText(_)
        | E::RedirectDamage(_)
        | E::CastLimit(_)
        | E::TargetingAsThough(_)
        | E::LoyaltyActivationLimit(_)
        | E::EndEffectAction(_)
        | E::ControlPlayer(_)
        | E::LegendRuleExemption(_)
        | E::CostModification(_)
        | E::BecomeBlocked(_)
        | E::PlayerCombatRule(_)
        | E::ChooseOption(_)
        | E::ChooseDirection(_) => Err(unlowered(s)),
    }
}

/// CR 608.2d: "tap or untap target permanent". The controller chooses one
/// of the options it is possible to perform as the instruction resolves;
/// each option is one evaluated verb, so the kernel judges what is possible
/// with the same feasibility as an optional instruction. Every option acts
/// on the same announcement, so the options announce at most one new
/// target between them.
fn instruction_choice(cx: &mut StepCx<'_>, e: &ast::EffectChoice) -> Result<Instruction, Failure> {
    let reject = |detail| step("choice", detail);
    if !matches!(&*e.who, ast::PlayerRef::You(_)) {
        return Err(reject("chooser"));
    }
    if !(2..=usize::from(u8::MAX)).contains(&e.options.len()) {
        return Err(reject("options"));
    }
    let announced = cx.program.targets.len();
    let mut options = Vec::with_capacity(e.options.len());
    for option in &e.options {
        let Instruction::Kernel { node, .. } = lower_step(cx, option)?;
        if !matches!(&node, kir::Node::Do(verb) if verb.is_evaluated()) || cx.result_from.is_some()
        {
            return Err(reject("option"));
        }
        options.push(node);
    }
    if cx.program.targets.len() > announced + 1 {
        return Err(reject("announcement"));
    }
    Ok(Instruction::Kernel {
        source_block: cx.source_block,
        node: kir::Node::Choose {
            // The choice binds nothing (its body is empty), so no later
            // node can read this id and its guard is released at once.
            var: cx.vars.bind().id(),
            chooser: kir::ChoiceBy::decision(PlayerExpr::you(cx.context)),
            domain: kir::ChoiceDomain::Instructions { options },
            body: Box::new(kir::Node::Seq(vec![])),
        },
    })
}

/// CR 608.2c: a lowerer that reads only `read` rejects a step that prints
/// any other field, at that field.
pub(crate) fn reads_only(s: &ast::Effect, read: &[&str]) -> Result<(), Failure> {
    match s.first_unread_field(read) {
        Some(field) => Err(step(s.tag(), field)),
        None => Ok(()),
    }
}

/// The printed duration a row requires.
fn required<'a>(
    effect: &str,
    duration: &'a Option<Box<ast::Duration>>,
) -> Result<&'a ast::Duration, Failure> {
    duration.as_deref().ok_or_else(|| step(effect, "duration"))
}

/// An effect no verb module lowers, by its archived tag (a keyword action
/// by its action).
fn unlowered(s: &ast::Effect) -> Failure {
    let reason = match s {
        ast::Effect::Variant52(action) => action.action.as_str(),
        ast::Effect::Recruit(_) => "recruit",
        _ => "unlowered",
    };
    step(s.tag(), reason)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn half_preserves_the_player_of_a_relative_creature_count() {
        let amount = serde_json::from_value(serde_json::json!({
            "amount": "half",
            "round": "up",
            "of": {
                "amount": "count",
                "of": {"types": ["creature"], "controlledBy": {"player": "they"}}
            }
        }))
        .unwrap();
        let mut program = SpellProgram::instructions(SpellTiming::Instant);
        let mut slots = BTreeMap::new();
        let mut cx = StepCx {
            program: &mut program,
            slots: &mut slots,
            event: EventRoles::default(),
            event_is_source: false,
            spell_source: true,
            floor: Floor::default(),
            subject: None,
            context: Context::Spell,
            source_block: 0,
            x: None,
            x_consumed: false,
            result_from: None,
            captured_result: None,
            captured_event_object: None,
            captured_target: None,
            own_zone_source: false,
            vars: &crate::compose::vars::VarIds::default(),
            pick_player: None,
            choice: None,
        };
        let player = PlayerExpr::target(0);
        assert_eq!(
            pilot_amount_relative(&mut cx, &amount, Some(&player)).unwrap(),
            Amount::Half {
                of: Box::new(Amount::Count {
                    set: SetExpr::battlefield(Pred(vec![
                        Atom::Type {
                            kind: CardKind::Creature
                        },
                        Atom::ControlledBy { player },
                    ])),
                }),
                round_up: true,
            }
        );
    }
}
