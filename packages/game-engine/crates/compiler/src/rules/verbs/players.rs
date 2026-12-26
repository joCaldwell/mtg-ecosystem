use super::*;

impl<'a> StepCx<'a> {
    /// CR 101.4, 608.2c: the player or players who do what is said of `who`
    /// here.
    pub(crate) fn doer(&mut self, who: &ast::PlayerRef) -> Result<PlayerExpr, Failure> {
        crate::operands::players(who, &mut self.at(None))?
            .doing()
            .ok_or_else(|| operand("player", variant(who)))
    }

    /// CR 608.2d: bind an indefinite actor at the point their action is reached.
    /// An explicit "choose an opponent" keeps the binding through its block.
    pub(super) fn acting(
        &mut self,
        who: &ast::PlayerRef,
        block: Option<&str>,
        body: impl FnOnce(&mut Self, PlayerExpr) -> Result<kir::Node, Failure>,
    ) -> Result<kir::Node, Failure> {
        use crate::operands::Who;
        let (chooser, players) = match who {
            ast::PlayerRef::PlayerOfChoice(choice) => {
                let Who::One(chooser) =
                    crate::operands::players(&choice.chooser, &mut self.at(None))?
                else {
                    return Err(operand("player", "chooser"));
                };
                (chooser, PlayerExpr::EachPlayer)
            }
            _ => match crate::operands::players(who, &mut self.at(None))? {
                Who::One(player) | Who::Each(player) => return body(self, player),
                Who::Some(players) => (PlayerExpr::you(self.context), players),
            },
        };
        self.chosen_player(kir::ChoiceBy::decision(chooser), players, block, body)
    }

    /// CR 608.2d: one of `players`, whom `chooser` or chance picks, bound for
    /// `body` and, named by `block`, for the instructions after it.
    pub(super) fn chosen_player(
        &mut self,
        chooser: kir::ChoiceBy,
        players: PlayerExpr,
        block: Option<&str>,
        body: impl FnOnce(&mut Self, PlayerExpr) -> Result<kir::Node, Failure>,
    ) -> Result<kir::Node, Failure> {
        let chosen = self.vars.bind();
        let var = chosen.id();
        let named = PlayerExpr::Is {
            who: Ref::BoundVar { id: var },
        };
        let node = kir::Node::Choose {
            var,
            chooser,
            domain: kir::ChoiceDomain::Players {
                players,
                minimum: Amount::fixed(1),
                maximum: Amount::fixed(1),
            },
            body: Box::new(body(self, named)?),
            keep: None,
        };
        if let Some(path) = block {
            chosen.name_opponent(path);
            chosen.hold();
        }
        Ok(node)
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
            P::AttackingPlayer(_) => match crate::references::player(who).map(|one| one.entry) {
                Some(crate::resolution::RefEntry::Ref(_)) => {
                    referent::player(self, who)?.ok_or_else(|| operand("player", "unresolved"))
                }
                _ => Ok(PlayerExpr::active()),
            },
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
            P::TargetPlayer(_) => self.target_players(who, PlayerExpr::EachPlayer),
            P::TargetOpponent(_) => self.target_players(who, PlayerExpr::opponents(self.context)),
            who => Err(operand("player", variant(who))),
        }
    }

    /// CR 115.1, 601.2c: one announced group of players.
    pub(super) fn target_players(
        &mut self,
        who: &ast::PlayerRef,
        among: PlayerExpr,
    ) -> Result<PlayerExpr, Failure> {
        use crate::operands::Occurrence;
        let occurrence = match who {
            ast::PlayerRef::TargetPlayer(t) => Occurrence::new(
                &t.selection_id,
                t.count.as_deref(),
                t.up_to.map(|_| true),
                t.random,
                None,
            )?,
            ast::PlayerRef::TargetOpponent(t) => Occurrence::new(
                &t.selection_id,
                t.count.as_deref(),
                t.up_to.map(|_| true),
                t.random,
                None,
            )?,
            _ => return Err(operand("player", "target occurrence")),
        };
        let number = targets::occurrence_number(self, occurrence)?;
        let mut target = TargetSpec::new(0, occurrence.id, vec![kir::TargetKind::player(among)]);
        target.number = number.clone();
        target.picker = targets::picker(self, occurrence)?;
        let slot = crate::operands::bind_target_group(self.program, self.slots, target)?;
        Ok(match !number.is_several() {
            true => PlayerExpr::target(slot),
            false => PlayerExpr::Targets { slot },
        })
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
