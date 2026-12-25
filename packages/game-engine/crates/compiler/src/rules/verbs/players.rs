use super::*;

impl<'a> StepCx<'a> {
    /// CR 101.4, 608.2c: the player or players who do what is said of `who`
    /// here.
    pub(crate) fn doer(&mut self, who: &ast::PlayerRef) -> Result<PlayerExpr, Failure> {
        crate::operands::players(who, &mut self.at(None))?
            .doing()
            .ok_or_else(|| operand("player", variant(who)))
    }

    /// CR 608.2c, 608.2h: the player a result or a member of the instruction
    /// around it is, before the words are read.
    pub(super) fn known_player(
        &mut self,
        who: &ast::PlayerRef,
    ) -> Result<Option<PlayerExpr>, Failure> {
        if let Some(path) = crate::references::player_path(who)
            && let Some(id) = self.vars.named(&path)
        {
            return Ok(Some(PlayerExpr::Is {
                who: Ref::BoundVar { id },
            }));
        }
        let ast::PlayerRef::Filtered(filtered) = who else {
            return Ok(None);
        };
        // CR 508.3b: the declaring opponent attacking the enchanted player.
        if filtered.filter.attacking_player.is_some() {
            return referent::player(self, who)?
                .filter(|p| *p == PlayerExpr::event(kir::EventPlayerRole::AttackingOpponent))
                .ok_or_else(|| operand("player", "attacking_opponent"))
                .map(Some);
        }
        card_result::player_result_read(filtered)
            .map(|read| card_result::reported_players(self, who, filtered, read))
            .transpose()
    }

    /// CR 601.2c, 608.2c, 608.2h: the player a reference names here.
    pub(super) fn that_player(&mut self, who: &ast::PlayerRef) -> Result<PlayerExpr, Failure> {
        use ast::PlayerRef as P;
        match who {
            P::ThatPlayer(_)
            | P::ThePlayer(_)
            | P::They(_)
            | P::DefendingPlayer(_)
            | P::ReplacementEventPlayer(_)
            | P::PreventionEventPlayer(_)
            | P::ChosenPlayer(_) => {
                referent::player(self, who)?.ok_or_else(|| operand("player", "unresolved"))
            }
            // CR 506.2: without an event that names one, the player whose
            // combat it is.
            P::AttackingPlayer(_) => {
                Ok(referent::player(self, who)?.unwrap_or_else(PlayerExpr::active))
            }
            P::Controller(relation) => {
                let object = pilot_object(self, &relation.of)?;
                Ok(referent::controller_of(self, object))
            }
            P::Owner(relation) => Ok(PlayerExpr::OwnerOf {
                object: pilot_object(self, &relation.of)?,
            }),
            // CR 115.4, 608.2h: "that player or that planeswalker's controller".
            P::ThatPlayerOrController(either) => match referent::resolve(self, &either.of)? {
                Ref::Target { slot, member: None } => Ok(PlayerExpr::target_or_controller(slot)),
                _ => Err(operand("player", "CR 115.4:target")),
            },
            P::TargetPlayer(target) => {
                let ast::PlayerRefTargetPlayer {
                    count: None,
                    up_to: None,
                    random: None,
                    selection_id: Some(id),
                } = target.as_ref()
                else {
                    return Err(operand("player", "target_player:qualified"));
                };
                self.target_player(id, PlayerExpr::EachPlayer)
            }
            P::TargetOpponent(target) => {
                let ast::PlayerRefTargetOpponent {
                    count: None,
                    up_to: None,
                    random: None,
                    selection_id: Some(id),
                } = target.as_ref()
                else {
                    return Err(operand("player", "target_opponent:qualified"));
                };
                self.target_player(id, PlayerExpr::opponents(self.context))
            }
            who => Err(operand("player", variant(who))),
        }
    }

    fn target_player(&mut self, id: &str, among: PlayerExpr) -> Result<PlayerExpr, Failure> {
        let things = vec![kir::TargetKind::player(among)];
        bind_target(self.program, self.slots, id, things).map(PlayerExpr::target)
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
    Ok(cx.doer(named)? == member && cx.doer(who)? == member)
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
