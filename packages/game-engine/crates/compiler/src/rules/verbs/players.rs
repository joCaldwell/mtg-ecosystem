use super::*;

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

pub(super) fn pilot_player(
    cx: &mut StepCx<'_>,
    who: &ast::PlayerRef,
) -> Result<PlayerExpr, Failure> {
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
        | ast::PlayerRef::ThePlayer(_)
        | ast::PlayerRef::They(_)
        | ast::PlayerRef::AttackingPlayer(_)
        | ast::PlayerRef::DefendingPlayer(_)
        | ast::PlayerRef::ReplacementEventPlayer(_)
        | ast::PlayerRef::PreventionEventPlayer(_) => {
            referent::player(cx, who)?.ok_or_else(|| operand("player", "unresolved"))
        }
        // CR 608.2c: "choose target opponent. ... the chosen player".
        ast::PlayerRef::ChosenPlayer(_)
            if crate::references::player(who).is_some_and(|named| {
                matches!(named.entry, crate::resolution::RefEntry::Ref(_))
            }) =>
        {
            referent::player(cx, who)?.ok_or_else(|| operand("player", "unresolved"))
        }
        ast::PlayerRef::Controller(relation) => {
            let object = pilot_object(cx, &relation.of)?;
            Ok(referent::controller_of(cx, object))
        }
        ast::PlayerRef::Owner(relation) => Ok(PlayerExpr::OwnerOf {
            object: pilot_object(cx, &relation.of)?,
        }),
        // CR 115.4, 608.2h: "that player or that planeswalker's controller".
        ast::PlayerRef::ThatPlayerOrController(either) => {
            match referent::resolve(cx, &either.of)? {
                Ref::Target { slot, member: None } => Ok(PlayerExpr::target_or_controller(slot)),
                _ => Err(operand("player", "CR 115.4:target")),
            }
        }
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
            crate::compose::condition::who(filtered, PlayerExpr::you(cx.context), cx.vars, excluded)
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
                vec![kir::TargetKind::player(PlayerExpr::opponents(cx.context))],
            )?)),
            _ => Err(operand("player", "target_opponent:qualified")),
        },
        who => lower_player_ref(cx.program, cx.slots, who.clone(), cx.context),
    }
}

/// CR 608.2c: whether `named` ("they", "that player") is each player of
/// the group `who` in turn. The member is bound only to compare the two.
pub(super) fn names_each(
    cx: &mut StepCx<'_>,
    who: &ast::PlayerRef,
    named: &ast::PlayerRef,
) -> Result<bool, Failure> {
    let path =
        crate::references::player_path(who).ok_or_else(|| operand("player", "member_unplaced"))?;
    let vars = cx.vars;
    let bound = vars.bind_named(&path);
    let member = PlayerExpr::Is {
        who: Ref::BoundVar { id: bound.id() },
    };
    Ok(pilot_player(cx, named)? == member && pilot_player(cx, who)? == member)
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
pub(super) fn check_optional_chooser(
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

/// CR 608.2d: "you may have [it] become ..." is the controller's choice as
/// the effect resolves; only "you" decides, and the setter is offered only
/// when it can apply (`kir::optional_feasible`).
pub(super) fn optional_setter(
    cx: &StepCx<'_>,
    effect: &str,
    optional: bool,
    decided_by: Option<&ast::PlayerRef>,
    lowered: Result<Instruction, Failure>,
) -> Result<Instruction, Failure> {
    let you = ast::PlayerRef::You(Box::new(ast::PlayerRefYou {}));
    check_optional_chooser(effect, optional, &you, decided_by)?;
    let Instruction::Kernel { node, source_block } = lowered?;
    let node = if optional {
        crate::compose::control::optional(PlayerExpr::you(cx.context), Box::new(node))?
    } else {
        node
    };
    Ok(Instruction::Kernel { node, source_block })
}
